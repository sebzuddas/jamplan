import { svelte } from '@sveltejs/vite-plugin-svelte'
import { defineConfig } from 'vite'

// Tauri expects a fixed dev port and must see Rust compile errors in the terminal.
export default defineConfig({
  plugins: [svelte()],
  clearScreen: false,
  worker: { format: 'es' }, // MapLibre starts its worker as a module worker
  server: { port: 1420, strictPort: true, watch: { ignored: ['**/crates/**', '**/target/**'] } },
  build: { target: 'es2022', sourcemap: true, chunkSizeWarningLimit: 2000 }, // maplibre is ~1 MB; fine for a desktop app
})
