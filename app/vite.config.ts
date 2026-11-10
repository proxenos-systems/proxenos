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
  // Vite's resolved root, which asset names are relative to (APP_DIR unless
  // the build runs from elsewhere with --config).
  let root = APP_DIR
  return {
    name: 'proxenos-bundled-packages',
    configResolved(config: { root: string }) {
      root = config.root
    },
    generateBundle(
      _options: unknown,
      bundle: Record<string, { type: string; moduleIds?: string[]; originalFileNames?: string[] }>,
    ) {
      const dirs = new Set<string>()
      const addPackageOf = (id: string) => {
        // The package root: the path up to the LAST node_modules segment
        // (the greedy `.*`) plus the package name, two segments when scoped.
        const m = /^(.*[\\/]node_modules[\\/](?:@[^\\/]+[\\/])?[^\\/]+)/.exec(id.replace(/^\0/, ''))
        if (m) dirs.add(m[1])
      }
      for (const chunk of Object.values(bundle)) {
        // An emitted asset (a font or image a package's CSS pulls in through
        // url()) names its source files: their package ships too.
        if (chunk.type === 'asset') {
          // The bundler names them relative to the root ("node_modules/x/a.woff2").
          for (const f of chunk.originalFileNames ?? []) addPackageOf(resolve(root, f))
          continue
        }
        if (chunk.type !== 'chunk') continue
        // No moduleIds would list nothing and pass every licence check.
        if (!Array.isArray(chunk.moduleIds)) throw new Error('proxenos-bundled-packages: a chunk has no moduleIds; the bundler changed its output')
        for (const id of chunk.moduleIds) {
          // Vite and Rolldown inject their own runtime as virtual modules
          // ("\0vite/modulepreload-polyfill.js"), which name no node_modules
          // path: the package that ships that code is the bundler itself.
          if (id.startsWith('\0vite/')) dirs.add(resolve(APP_DIR, 'node_modules/vite'))
          if (id.startsWith('\0rolldown')) dirs.add(resolve(APP_DIR, 'node_modules/rolldown'))
          addPackageOf(id)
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
