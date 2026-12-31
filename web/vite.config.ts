import { fileURLToPath } from 'node:url'
import react from '@vitejs/plugin-react'
import { defineConfig, type Plugin } from 'vite'

// The page reads the engine's first pack while its own scripts are still on their way.
const engineFirst: Plugin = {
  name: 'engine-first',
  apply: 'build',
  transformIndexHtml: (_, { path }) => (path === '/index.html' ? [{ tag: 'script', attrs: { type: 'module', async: true, src: './engine/early.js' }, injectTo: 'head' }] : []),
}

// The kit package is served from wherever a host puts it, so every asset path is relative.
export default defineConfig({
  base: './',
  plugins: [react(), engineFirst],
  resolve: {
    // @kition/base may be linked from kition-base (KITION_LINK=1); one React for the page.
    dedupe: ['react', 'react-dom'],
  },
  optimizeDeps: { exclude: ['@kition/base'] },
  worker: { format: 'es' },
  server: {
    port: 5181,
    fs: { allow: [fileURLToPath(new URL('..', import.meta.url)), fileURLToPath(new URL('../../kition-base', import.meta.url)), fileURLToPath(new URL('../../kition-tessera', import.meta.url))] },
  },
  build: {
    outDir: 'dist',
    rollupOptions: { input: { index: fileURLToPath(new URL('index.html', import.meta.url)), dev: fileURLToPath(new URL('dev.html', import.meta.url)) } },
  },
})
