import { useSyncExternalStore } from 'react';

/** OPS-05 · La app instalable (PWA): registra el service worker (`public/sw.js`, solo para la página «Sin conexión»)
 * y guarda la invitación del navegador a instalarla, que se ofrece en Mi cuenta. */

interface InvitacionAInstalar extends Event {
  prompt(): Promise<void>;
  userChoice: Promise<{ outcome: 'accepted' | 'dismissed' }>;
}

let invitacion: InvitacionAInstalar | null = null;
const oyentes = new Set<() => void>();
const avisar = () => oyentes.forEach((oyente) => oyente());

/** Una vez, al cargar la app. */
export function iniciarInstalacion() {
  if ('serviceWorker' in navigator) {
    window.addEventListener('load', () => {
      // Sin HTTPS o sin red, la app funciona igual (solo que sin la página «Sin conexión»).
      navigator.serviceWorker.register('/sw.js').catch(() => undefined);
    });
  }
  window.addEventListener('beforeinstallprompt', (evento) => {
    // Para el botón de Mi cuenta, en lugar del aviso del navegador.
    evento.preventDefault();
    invitacion = evento as InvitacionAInstalar;
    avisar();
  });
  window.addEventListener('appinstalled', () => {
    invitacion = null;
    avisar();
  });
}

function suscribir(oyente: () => void) {
  oyentes.add(oyente);
  return () => {
    oyentes.delete(oyente);
  };
}

/** La app se abrió instalada, en su propia ventana. */
export function abiertaInstalada(): boolean {
  return window.matchMedia('(display-mode: standalone)').matches || (navigator as { standalone?: boolean }).standalone === true;
}

/** iPhone o iPad: allá se instala desde Safari («Agregar a inicio»), sin invitación del navegador. */
export function esIos(): boolean {
  const agente = navigator.userAgent;
  return /iPhone|iPad|iPod/.test(agente) || (agente.includes('Macintosh') && navigator.maxTouchPoints > 1);
}

/** `disponible`: el navegador ofrece instalarla (Chrome, Edge, Samsung Internet). `instalar` abre su diálogo y dice si
 * la persona aceptó. */
export function useInstalacion() {
  const disponible = useSyncExternalStore(
    suscribir,
    () => invitacion !== null,
    () => false,
  );
  const instalar = async () => {
    const actual = invitacion;
    if (!actual) return false;
    invitacion = null;
    avisar();
    await actual.prompt();
    return (await actual.userChoice).outcome === 'accepted';
  };
  return { disponible, instalar };
}
