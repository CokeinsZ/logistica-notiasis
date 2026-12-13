import { useState } from 'react';

type Tema = 'light' | 'dark';

function temaActual(): Tema {
  const elegido = document.documentElement.getAttribute('data-theme');
  if (elegido === 'light' || elegido === 'dark') return elegido;
  return matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
}

/** Tema claro u oscuro. Se guarda en `notiasis_tema`. */
export function useTema() {
  const [tema, setTema] = useState<Tema>(temaActual);
  const alternar = () => {
    const nuevo: Tema = tema === 'dark' ? 'light' : 'dark';
    document.documentElement.setAttribute('data-theme', nuevo);
    try {
      localStorage.setItem('notiasis_tema', JSON.stringify(nuevo));
    } catch {
      // Sin almacenamiento (modo privado): el tema vale solo para esta visita.
    }
    setTema(nuevo);
  };
  return { tema, alternar };
}
