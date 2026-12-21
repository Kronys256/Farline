import { defineStore } from 'pinia';
import { ref } from 'vue';
import type { PlaceKey } from '@/backend';

export const useUi = defineStore('ui', () => {
  /** Place chosen on the map or in the search; `null` means quick connect. */
  const selected = ref<PlaceKey | null>(null);
  const settingsOpen = ref(false);
  /** Bumped to ask the map to frame the selection. */
  const focusRequest = ref(0);

  function select(key: PlaceKey | null, focus = true) {
    selected.value = key;
    if (focus) focusRequest.value++;
  }

  return { selected, settingsOpen, focusRequest, select };
});
