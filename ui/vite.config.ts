/// <reference types="vitest/config" />
import { readFileSync } from 'node:fs';
import { fileURLToPath, URL } from 'node:url';
import vue from '@vitejs/plugin-vue';
import { defineConfig, type Plugin } from 'vite';

// The product name lives in brand.json at the repository root (docs/renaming.md).
const brand = JSON.parse(readFileSync(new URL('../brand.json', import.meta.url), 'utf8')) as {
  name: string;
  id: string;
};

// Shown by the update and "What's new" dialogs.
const changelog = readFileSync(new URL('../CHANGELOG.md', import.meta.url), 'utf8');

const pkg = JSON.parse(readFileSync(new URL('./package.json', import.meta.url), 'utf8')) as { version: string };

/** Replaces %BRAND_NAME% in index.html. */
function brandHtml(): Plugin {
  return {
    name: 'brand-html',
    transformIndexHtml: (html) => html.replaceAll('%BRAND_NAME%', brand.name),
  };
}

// Tauri expects a fixed port. The webview never fetches anything from the
// network: fonts and map data are bundled.
export default defineConfig(({ mode }) => ({
  plugins: [vue(), brandHtml()],
  clearScreen: false,
  resolve: {
    alias: { '@': fileURLToPath(new URL('./src', import.meta.url)) },
  },
  define: {
    __MOCK__: JSON.stringify(mode === 'mock' || mode === 'test'),
    __BRAND__: JSON.stringify({ name: brand.name, id: brand.id }),
    __VERSION__: JSON.stringify(pkg.version),
    __CHANGELOG__: JSON.stringify(changelog),
  },
  server: {
    port: 5173,
    strictPort: true,
  },
  build: {
    target: 'es2022',
    sourcemap: mode === 'mock',
  },
  test: {
    environment: 'jsdom',
    include: ['src/**/*.test.ts'],
  },
}));
