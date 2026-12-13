import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';

import { iniciarInstalacion } from '@compartido/instalacion';

import { Aplicacion } from './Aplicacion';

iniciarInstalacion();

const raiz = document.getElementById('app');
if (raiz) {
  createRoot(raiz).render(
    <StrictMode>
      <Aplicacion />
    </StrictMode>,
  );
}
