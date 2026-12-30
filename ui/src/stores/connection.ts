import { defineStore } from 'pinia';
import { computed, ref, shallowRef } from 'vue';
import {
  isAppError,
  type AppError,
  type IpInsights,
  type PlaceKey,
  type StatusReport,
  type Target,
  type TunnelStats,
  type Unsubscribe,
} from '@/backend';
import { useBackend } from '@/backend/instance';
import { useCatalog } from './catalog';
import { useSettings } from './settings';

/** Exponential smoothing of the rates, so the numbers do not jump every second. */
const SMOOTHING = 0.4;
/** Extra insights requests while the routes settle after a state change. */
const INSIGHTS_RETRIES = 3;
const INSIGHTS_RETRY_MS = 2000;

function toTarget(key: PlaceKey | null, p2p: boolean): Target {
  if (!key) return { kind: 'quick', p2p };
  const [kind, id] = key.split(':') as [string, string];
  const n = Number(id);
  if (kind === 'country') return { kind: 'country', countryId: n, p2p };
  if (kind === 'city') return { kind: 'city', cityId: n, p2p };
  return { kind: 'server', serverId: n };
}

function asError(e: unknown): AppError {
  return isAppError(e) ? e : { code: 'internal', message: String(e) };
}

export const useConnection = defineStore('connection', () => {
  const report = ref<StatusReport>({ state: 'disconnected', sinceUnixMs: Date.now(), trafficBlocked: false });
  const stats = shallowRef<TunnelStats>();
  const rates = ref({ down: 0, up: 0 });
  const now = ref(Date.now());
  const insights = shallowRef<IpInsights>();
  const insightsLoading = ref(false);
  /** Where the user is when not protected: start of the route on the map. */
  const home = shallowRef<{ latitude: number; longitude: number }>();
  /** Failure of the last action (connect, disconnect), shown under the button. */
  const actionError = ref<AppError | null>(null);
  /** The manager service cannot be reached. */
  const serviceError = ref<AppError | null>(null);
  /** The place the user asked for, kept for the recents list. */
  const pendingPlace = ref<PlaceKey | null>(null);
  const busy = ref(false);
  /**
   * A connection asked for and not settled yet. Between the click and the
   * service's own connecting state the app picks a server (one API call),
   * and while switching the service first checks the new server: show the
   * course to the chosen place at once instead of the old state.
   */
  const request = shallowRef<{ key: PlaceKey | null; fromServerId?: number; seenConnecting: boolean } | null>(null);

  let unsubscribe: Unsubscribe | undefined;
  let clock: ReturnType<typeof setInterval> | undefined;

  const state = computed(() => {
    const s = report.value.state;
    return request.value && s !== 'connecting' && s !== 'reconnecting' ? 'connecting' : s;
  });
  /** No connection can be asked for right now. */
  const locked = computed(
    () =>
      busy.value ||
      !!serviceError.value ||
      state.value === 'disconnecting' ||
      (state.value === 'disconnected' && !!report.value.conflict),
  );
  const isActive = computed(() => ['connecting', 'connected', 'reconnecting'].includes(state.value));
  const elapsedMs = computed(() => Math.max(0, now.value - report.value.sinceUnixMs));

  /**
   * Server and city of the current connection, from the catalog. While a new
   * connection is asked for, the chosen place until the service names its server.
   */
  const destination = computed(() => {
    const catalog = useCatalog();
    const server = report.value.server;
    const pending = request.value;
    const known = server && (!pending || (report.value.state === 'connecting' && server.id !== pending.fromServerId));
    if (pending && !known) {
      const place = pending.key ? catalog.place(pending.key) : undefined;
      return place ? { server: undefined, info: undefined, place } : undefined;
    }
    if (!server) return undefined;
    const s = catalog.serverById(server.id);
    const place = s?.cityId != null ? catalog.place(`city:${s.cityId}`) : undefined;
    return { server: s, info: server, place };
  });

  function onState(next: StatusReport) {
    serviceError.value = null;
    const previous = report.value.state;
    report.value = next;
    const pending = request.value;
    if (pending) {
      if (next.state === 'connecting') request.value = { ...pending, seenConnecting: true };
      else if (pending.seenConnecting && next.state !== 'reconnecting') request.value = null;
    }
    if (next.state !== previous && (next.state === 'connected' || next.state === 'disconnected')) {
      if (next.state === 'disconnected') {
        stats.value = undefined;
        rates.value = { down: 0, up: 0 };
      }
      void refreshInsights();
    }
  }

  function onStats(next: TunnelStats) {
    const prev = stats.value;
    stats.value = next;
    if (!prev) return;
    const dt = (next.atUnixMs - prev.atUnixMs) / 1000;
    if (dt <= 0) return;
    const down = Math.max(0, next.rxBytes - prev.rxBytes) / dt;
    const up = Math.max(0, next.txBytes - prev.txBytes) / dt;
    rates.value = {
      down: rates.value.down * (1 - SMOOTHING) + down * SMOOTHING,
      up: rates.value.up * (1 - SMOOTHING) + up * SMOOTHING,
    };
  }

  /**
   * Asks for the public IP. After a state change the routes may still be
   * settling: when the answer contradicts the state (protected while
   * disconnected, or the reverse), it asks again a few times. A failure
   * clears the value rather than leaving one that may be stale.
   */
  async function refreshInsights() {
    insightsLoading.value = true;
    try {
      let value = await useBackend().insights();
      for (let attempt = 0; attempt < INSIGHTS_RETRIES; attempt++) {
        const expected = report.value.state === 'connected' ? true : report.value.state === 'disconnected' ? false : undefined;
        if (expected === undefined || value.protected === expected) break;
        await new Promise((resolve) => setTimeout(resolve, INSIGHTS_RETRY_MS));
        value = await useBackend().insights();
      }
      insights.value = value;
      if (!value.protected && value.latitude != null && value.longitude != null) {
        const round = (n: number) => Math.round(n * 10) / 10;
        const next = { latitude: round(value.latitude), longitude: round(value.longitude) };
        home.value = next;
        const settings = useSettings();
        const last = settings.settings.lastHome;
        if (last?.latitude !== next.latitude || last?.longitude !== next.longitude) {
          await settings.update({ lastHome: next });
        }
      }
    } catch {
      // Nothing else depends on it; the panel says the IP is unknown.
      insights.value = undefined;
    } finally {
      insightsLoading.value = false;
    }
  }

  async function init() {
    clock ??= setInterval(() => (now.value = Date.now()), 1000);
    home.value ??= useSettings().settings.lastHome ?? undefined;
    const backend = useBackend();
    // Subscribe first: the stream reports the service coming back later on.
    try {
      unsubscribe ??= await backend.subscribe({
        onState,
        onStats,
        onService: (e) => (serviceError.value = e),
      });
    } catch (e) {
      serviceError.value = asError(e);
    }
    try {
      onState(await backend.status());
    } catch (e) {
      serviceError.value = asError(e);
    }
    await refreshInsights();
  }

  /** `null` is quick connect: the preferred place, or the fastest server. */
  async function connect(place: PlaceKey | null) {
    const settings = useSettings();
    const key = place ?? useCatalog().preferred?.key ?? null;
    actionError.value = null;
    pendingPlace.value = key;
    busy.value = true;
    request.value = { key, fromServerId: report.value.server?.id, seenConnecting: false };
    try {
      const { killSwitch, dns, allowLan } = settings.settings;
      await useBackend().connect(toTarget(key, p2pOnly.value), { killSwitch, dns, allowLan });
      if (key) await settings.pushRecent(key);
    } catch (e) {
      request.value = null;
      actionError.value = asError(e);
    } finally {
      busy.value = false;
    }
  }

  async function disconnect() {
    actionError.value = null;
    request.value = null;
    busy.value = true;
    try {
      await useBackend().disconnect();
    } catch (e) {
      actionError.value = asError(e);
    } finally {
      busy.value = false;
    }
  }

  const p2pOnly = ref(false);

  function dispose() {
    unsubscribe?.();
    unsubscribe = undefined;
    if (clock !== undefined) clearInterval(clock);
    clock = undefined;
  }

  return {
    report,
    stats,
    rates,
    now,
    insights,
    insightsLoading,
    home,
    actionError,
    serviceError,
    pendingPlace,
    busy,
    p2pOnly,
    state,
    locked,
    isActive,
    elapsedMs,
    destination,
    request,
    init,
    connect,
    disconnect,
    refreshInsights,
    dispose,
  };
});
