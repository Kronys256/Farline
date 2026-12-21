/// <reference types="vite/client" />

/** `true` in the browser mock build (`vite --mode mock`) and in unit tests. */
declare const __MOCK__: boolean;

/** Product name from brand.json (see docs/renaming.md). */
declare const __BRAND__: { name: string; id: string };

/** Version from ui/package.json. */
declare const __VERSION__: string;

/** CHANGELOG.md at the repository root, as of the build. */
declare const __CHANGELOG__: string;

declare module '*.vue' {
  import type { DefineComponent } from 'vue';
  const component: DefineComponent<object, object, unknown>;
  export default component;
}
