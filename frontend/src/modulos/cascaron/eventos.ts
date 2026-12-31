import { useQueryClient } from '@tanstack/react-query';
import { useEffect } from 'react';

/** Qué consultas recargar según el tema del cambio (los publica el backend con pg_notify). */
const CONSULTAS_POR_TEMA: Record<string, string[]> = {
  // Quién confirma cambia el reparto y lo que cada persona ve en Mi día y en el seguimiento (fase 8).
  miembros: ['equipo', 'avisos', 'mis-empresas', 'reparto', 'mi-dia', 'seguimiento'],
  invitaciones: ['invitaciones'],
  // EMP-21 · Una pausa activa programada o cancelada: la lista del equipo y la pausa de quien confirma.
  pausas: ['pausas', 'mis-empresas'],
  perfiles: ['perfiles'],
  // Los ajustes cambian la espera de las marcas y el monto del anticipo.
  configuracion: ['configuracion', 'mi-dia', 'por-pasar', 'gestion'],
  empresa: ['empresa', 'mis-empresas'],
  // Las oficinas salen en la ficha y en el WhatsApp de oficina (en las consultas de `gestion`).
  envios: ['envios', 'plataforma', 'gestion'],
  // Los precios del catálogo cambian la alerta de precio de Mi día y de la ficha; el nombre de un producto sale en
  // las ciudades donde va con otra transportadora.
  productos: ['productos', 'proveedores', 'productos-sin-catalogo', 'mi-dia', 'gestion', 'envios'],
  // La sincronización registró pedidos o alguien cambió el grupo de un estado.
  // Un pedido que sale de pendiente deja Mi día y «Por pasar a Dropi», entra en la línea de tiempo y cambia el
  // tablero y lo «sin marcar» del desempeño; uno que entra o sale de novedad u oficina cambia el seguimiento.
  pedidos: ['pedidos', 'estados-dropi', 'productos-sin-catalogo', 'mi-dia', 'por-pasar', 'gestion', 'tablero', 'desempeno', 'reparto', 'seguimiento'],
  // Gestiones, notas y anticipos (fase 5), el desempeño que sale de ellas (fase 6), quién trabaja cada pedido y el
  // seguimiento de novedades y oficina (fase 8).
  gestion: ['mi-dia', 'por-pasar', 'gestion', 'desempeno', 'reparto', 'seguimiento'],
  // Un corte tomado (a su hora o a mano) o las horas cambiadas.
  cortes: ['cortes'],
  // CAJ-01 · Los costos del mes cambian la caja del reporte (en las consultas del tablero).
  costos: ['costos', 'tablero'],
  etiquetas: ['etiquetas'],
  // Las marcas de un cliente salen como alerta en Mi día y en la ficha (fase 8).
  clientes: ['clientes', 'mi-dia', 'gestion'],
  // Los motivos de cancelación: los que se eligen al cancelar y cómo se ven los cancelados (fase 8).
  motivos: ['motivos', 'mi-dia', 'por-pasar', 'gestion', 'desempeno'],
  // Las plantillas cambian los mensajes del WhatsApp (en las consultas de `gestion`).
  plantillas: ['plantillas', 'gestion'],
  // Cuentas, pruebas del token, vueltas y conciliación.
  dropi: ['dropi'],
};

/** Cuánto se espera para volver a conectar cuando el servidor rechazó la conexión. */
const REINTENTAR_MS = 15_000;

/** NOT-04 · Cambios en vivo de la empresa por SSE. Si la conexión cae, el navegador reconecta solo y,
 * mientras tanto, sigue el refresco cada 3 minutos. Si el servidor la rechaza (se cerró la sesión, o se está
 * reiniciando), el navegador no vuelve a intentar: se mira enseguida si la persona sigue adentro y se reintenta. */
export function useEventosEnVivo(empresa: number | null) {
  const consultas = useQueryClient();
  useEffect(() => {
    if (empresa === null || typeof EventSource === 'undefined') return;
    let fuente: EventSource | null = null;
    let espera: number | undefined;
    const alCambio = (evento: MessageEvent<string>) => {
      const claves = CONSULTAS_POR_TEMA[evento.data];
      if (!claves) {
        void consultas.invalidateQueries();
        return;
      }
      for (const clave of claves) void consultas.invalidateQueries({ queryKey: [clave] });
    };
    const conectar = () => {
      const nueva = new EventSource(`/api/v1/eventos?empresa=${empresa}`);
      nueva.addEventListener('cambio', alCambio);
      nueva.addEventListener('error', () => {
        if (nueva.readyState !== EventSource.CLOSED) return;
        void consultas.invalidateQueries({ queryKey: ['mis-empresas'] });
        espera = window.setTimeout(conectar, REINTENTAR_MS);
      });
      fuente = nueva;
    };
    conectar();
    return () => {
      window.clearTimeout(espera);
      fuente?.close();
    };
  }, [empresa, consultas]);
}
