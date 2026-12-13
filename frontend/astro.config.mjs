// @ts-check
import react from '@astrojs/react';
import { defineConfig } from 'astro/config';

// Salida estática: la API sirve los archivos (ADR 0013) y en producción no hay Node.
// Nada en línea (ni estilos ni scripts): la política de contenido de las páginas solo permite 'self'.
export default defineConfig({
  output: 'static',
  integrations: [react()],
  redirects: { '/': '/app/' },
  build: { inlineStylesheets: 'never' },
  vite: {
    build: { assetsInlineLimit: 0 },
    // `pnpm dev`: la API de `make dev` en el mismo origen.
    server: { proxy: { '/api': 'http://127.0.0.1:8000' } },
  },
});
