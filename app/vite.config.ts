/// <reference types="vitest/config" />
import { defineConfig } from 'vite'
import { svelte } from '@sveltejs/vite-plugin-svelte'

// https://vite.dev/config/
export default defineConfig({
  plugins: [svelte()],
  // The frontend's committed tests (`bun run test`, run by vitest under
  // Node): the app's pure derivations and its runes modules with the
  // Tauri invoke layer mocked. Nothing here ships.
  test: {
    include: ['tests/**/*.test.ts'],
    environment: 'node',
  },
})
