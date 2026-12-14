import { mensajeDeError } from '@compartido/api/cliente';

import { useMiDia } from './consultas';
import { TarjetasDeGestion } from './TarjetasDeGestion';

/** Los pendientes que pasaron del «Día 7» sin confirmar ni cancelar: ya no salen en Mi día (salvo que se busquen allí),
 * sino en este apartado de Pedidos, con las mismas tarjetas para trabajarlos. Cada quien ve lo que le toca (fase 8);
 * el administrador, todo. Lo pone la app en la página de Pedidos, así `pedidos` no depende de `gestion`. */
export function PendientesViejos() {
  const dia = useMiDia({ filtro: 'viejos' });

  if (dia.isPending) return <p className="cargando">Cargando los pendientes más viejos…</p>;
  if (dia.error && !dia.data)
    return (
      <div className="aviso" role="alert">
        {mensajeDeError(dia.error)}
      </div>
    );
  const d = dia.data;
  if (!d) return null;
  const desde = d.hasta_el_dia + 1;
  const titulo = `Pendientes del Día ${desde} o más`;

  return (
    <section aria-labelledby="titulo-pendientes-viejos" className="pendientes-viejos">
      <h3 id="titulo-pendientes-viejos" className="grupo-ruta dia_3">
        {titulo} · {d.coinciden}
      </h3>
      <p className="pequeno">
        Llevan más de {d.hasta_el_dia} días sin confirmar ni cancelar: ya no salen en Mi día, salvo que los busques allí. Trabájalos aquí como en
        Mi día.
      </p>
      <TarjetasDeGestion
        hoy={d.hoy}
        resumen={
          <p className="pequeno" aria-live="polite">
            {d.coinciden === 0
              ? `No hay pendientes del Día ${desde} o más. ¡Todo al día! 🎉`
              : d.coinciden > d.tarjetas.length
                ? `Los primeros ${d.tarjetas.length} de ${d.coinciden}: busca arriba para encontrar uno en particular.`
                : `${d.coinciden} ${d.coinciden === 1 ? 'pedido' : 'pedidos'}: primero los que no tienen ninguna gestión, del más viejo al más nuevo.`}
          </p>
        }
        grupos={[{ clave: 'viejos', nombre: titulo, tarjetas: d.tarjetas }]}
      />
    </section>
  );
}
