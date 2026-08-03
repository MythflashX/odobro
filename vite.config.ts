/// <reference types="vitest/config" />
import { defineConfig } from 'vitest/config'
import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'
import path from 'node:path'

// `import.meta.dirname` rather than `__dirname` — the config is ESM and Vite's
// native config loader does not shim CommonJS globals.
const projectRoot = import.meta.dirname

// Tauri drives the dev server on a fixed port and expects a deterministic
// output directory; both are pinned here rather than left to defaults.
export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: {
    alias: { '@': path.resolve(projectRoot, './src') },
  },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: {
      // The Rust crate has its own watcher; letting Vite walk `target/` costs
      // hundreds of milliseconds of startup for nothing.
      ignored: ['**/src-tauri/**'],
    },
  },
  build: {
    outDir: 'dist',
    // The bundled webviews are all evergreen, so there is no reason to ship
    // transpiled-down output.
    target: ['chrome110', 'safari15'],
    sourcemap: false,
    emptyOutDir: true,
  },
  test: {
    // The suite covers pure logic (formatting, keymaps, contribution
    // filtering), so it runs on the node environment. Component tests would
    // need `environment: 'jsdom'` here plus jsdom and @testing-library/react,
    // which currently require Node 22+.
    environment: 'node',
    include: ['src/**/*.test.{ts,tsx}'],
    globals: true,
  },
})
