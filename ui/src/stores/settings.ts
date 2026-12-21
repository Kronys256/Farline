import { defineStore } from 'pinia';
import { ref } from 'vue';
import { defaultSettings, type PlaceKey, type Settings } from '@/backend';
import { useBackend } from '@/backend/instance';

const MAX_RECENTS = 8;

export const useSettings = defineStore('settings', () => {
  const settings = ref<Settings>(defaultSettings());
  const loaded = ref(false);

  async function load() {
    settings.value = { ...defaultSettings(), ...(await useBackend().loadSettings()) };
    loaded.value = true;
  }

  async function update(patch: Partial<Settings>) {
    settings.value = { ...settings.value, ...patch };
    await useBackend().saveSettings(settings.value);
  }

  const isFavorite = (key: PlaceKey) => settings.value.favorites.includes(key);

  function toggleFavorite(key: PlaceKey) {
    const favorites = isFavorite(key)
      ? settings.value.favorites.filter((k) => k !== key)
      : [...settings.value.favorites, key];
    return update({ favorites });
  }

  function pushRecent(key: PlaceKey) {
    const recents = [key, ...settings.value.recents.filter((k) => k !== key)].slice(0, MAX_RECENTS);
    return update({ recents });
  }

  return { settings, loaded, load, update, isFavorite, toggleFavorite, pushRecent };
});
