/// <reference types="vitest/config" />
import { defineConfig } from 'vite'
import { svelte } from '@sveltejs/vite-plugin-svelte'
import { mkdirSync, writeFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

// The npm packages this build actually bundles, for the third-party licence
// texts the desktop artifacts ship (tools/licences/licences.mjs
// --js-packages; rr-licence-texts-7). It reads the bundle, not package.json:
// `svelte` is a devDependency whose runtime ships, while `marked` and
// `dompurify` ship only if something imports them.
const APP_DIR = dirname(fileURLToPath(import.meta.url))
const JS_PACKAGES = resolve(APP_DIR, '../target/licences/app-js-packages.json')

function bundledPackages() {
  return {
    name: 'proxenos-bundled-packages',
    generateBundle(_options: unknown, bundle: Record<string, { type: string; moduleIds?: string[] }>) {
      const dirs = new Set<string>()
      for (const chunk of Object.values(bundle)) {
        if (chunk.type !== 'chunk') continue
        for (const id of chunk.moduleIds ?? []) {
          // Vite and Rolldown inject their own runtime as virtual modules
          // ("\0vite/modulepreload-polyfill.js"), which name no node_modules
          // path: the package that ships that code is the bundler itself.
          if (id.startsWith('\0vite/')) dirs.add(resolve(APP_DIR, 'node_modules/vite'))
          if (id.startsWith('\0rolldown')) dirs.add(resolve(APP_DIR, 'node_modules/rolldown'))
          // The package root: the path up to the LAST node_modules segment
          // (the greedy `.*`) plus the package name, two segments when scoped.
          const m = /^(.*[\\/]node_modules[\\/](?:@[^\\/]+[\\/])?[^\\/]+)/.exec(id.replace(/^\0/, ''))
          if (m) dirs.add(m[1])
        }
      }
      mkdirSync(dirname(JS_PACKAGES), { recursive: true })
      writeFileSync(JS_PACKAGES, `${JSON.stringify([...dirs].sort(), null, 2)}\n`)
    },
  }
}

// https://vite.dev/config/
export default defineConfig({
  plugins: [svelte(), bundledPackages()],
  // The frontend's committed tests (`bun run test`, run by vitest under
  // Node): the app's pure derivations and its runes modules with the
  // Tauri invoke layer mocked. Nothing here ships.
  test: {
    include: ['tests/**/*.test.ts'],
    environment: 'node',
  },
})
