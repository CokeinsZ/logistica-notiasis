import type { Motivo } from './consultas';

/** GES-06 · ¿Por qué se canceló? Un botón por motivo activo: elegirlo marca el pedido como cancelado. */
export function ElegirMotivo({
  motivos,
  ocupado,
  alElegir,
  alVolver,
}: {
  motivos: Motivo[];
  ocupado: boolean;
  alElegir: (motivo: number) => void;
  alVolver: () => void;
}) {
  return (
    <fieldset className="elegir-motivo">
      <legend>¿Por qué se canceló?</legend>
      <div className="acciones">
        {motivos.map((m) => (
          <button key={m.id} type="button" className="boton" disabled={ocupado} onClick={() => alElegir(m.id)}>
            {m.nombre}
          </button>
        ))}
        <button type="button" className="boton" onClick={alVolver}>
          Volver
        </button>
      </div>
    </fieldset>
  );
}
