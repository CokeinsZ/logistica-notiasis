import { useState, type SubmitEvent } from 'react';

import { useCambio } from '@compartido/api/cambio';
import { ErrorApi, mensajeDeError } from '@compartido/api/cliente';
import { aUnidadMenor, dinero, paraEscribir } from '@compartido/formato/dinero';
import { Campo, CampoLista, Dialogo, Mensaje } from '@compartido/ui';

import { guardarCostosDelMes, useCostosDelMes, type CostosDeTienda } from '../consultas';
import { porcentaje } from '../formato';
import { errorDeMonto, leerNumero } from '../numeros';
import { meses } from '../rangos';

/** Un costo guardado, como se escribe; vacío si nadie lo ha escrito. */
const escrito = (valor: number | null | undefined, moneda: string) => (valor == null ? '' : paraEscribir(valor, moneda).replace('.', ','));

type Guardado = ReturnType<typeof useGuardarCostos>;

function useGuardarCostos() {
  return useCambio(guardarCostosDelMes, ['costos', 'tablero']);
}

function FormularioDeCostos({ tienda, mes, guardado }: { tienda: CostosDeTienda; mes: string; guardado: Guardado }) {
  const { moneda } = tienda;
  const [administrativos, setAdministrativos] = useState(() => escrito(tienda.administrativos, moneda));
  const [publicidad, setPublicidad] = useState(() => escrito(tienda.publicidad, moneda));
  const enMenor = (texto: string) => aUnidadMenor(leerNumero(texto) || 0, moneda);
  const error = guardado.error instanceof ErrorApi ? guardado.error : null;
  const malEscrito = errorDeMonto(administrativos) !== undefined || errorDeMonto(publicidad) !== undefined;
  // El % del valor de lo creado en el mes, mientras se escribe.
  const parte = (texto: string) =>
    tienda.valor_creado > 0
      ? `${porcentaje(enMenor(texto), tienda.valor_creado)} de los ${dinero(tienda.valor_creado, moneda)} creados en el mes`
      : 'Sin pedidos creados en el mes';
  const alGuardar = (evento: SubmitEvent) => {
    evento.preventDefault();
    guardado.mutate({
      tienda_id: tienda.tienda_id,
      mes,
      administrativos: enMenor(administrativos),
      publicidad: enMenor(publicidad),
      version: tienda.version,
    });
  };
  return (
    <form onSubmit={alGuardar}>
      <div className="calculadora-campos">
        <Campo
          etiqueta={`Administrativos (${moneda})`}
          ayuda={parte(administrativos)}
          inputMode="decimal"
          autoComplete="off"
          placeholder="0"
          value={administrativos}
          error={errorDeMonto(administrativos) ?? error?.campo('administrativos')}
          onChange={(e) => setAdministrativos(e.target.value)}
        />
        <Campo
          etiqueta={`Publicidad (${moneda})`}
          ayuda={parte(publicidad)}
          inputMode="decimal"
          autoComplete="off"
          placeholder="0"
          value={publicidad}
          error={errorDeMonto(publicidad) ?? error?.campo('publicidad')}
          onChange={(e) => setPublicidad(e.target.value)}
        />
      </div>
      <div className="acciones">
        <button type="submit" className="boton primario" disabled={guardado.isPending || malEscrito}>
          {guardado.isPending ? 'Guardando…' : 'Guardar'}
        </button>
      </div>
    </form>
  );
}

/** Los costos de una tienda en el mes, con lo que pasó al guardarlos. */
function CostosDeUnaTienda({ tienda, mes }: { tienda: CostosDeTienda; mes: string }) {
  const guardado = useGuardarCostos();
  const cambiados = guardado.error instanceof ErrorApi && guardado.error.codigo === 'registro_cambiado';
  return (
    <div className="tarjeta costos-de-tienda" role="group" aria-label={`Costos de ${tienda.tienda}`}>
      <h4>
        {tienda.tienda} {tienda.version == null && <span className="insignia">Sin escribir</span>}
      </h4>
      {/* Con otra versión (los guardó alguien, o esta misma persona), el formulario vuelve a empezar con lo nuevo. */}
      <FormularioDeCostos key={tienda.version ?? 0} tienda={tienda} mes={mes} guardado={guardado} />
      {cambiados ? (
        <p className="mensaje error" role="alert">
          Otra persona cambió estos costos mientras los editabas: ya están los nuevos, revísalos y vuelve a guardar.
        </p>
      ) : (
        <Mensaje error={guardado.error} exito={guardado.isSuccess ? 'Costos guardados.' : null} />
      )}
    </div>
  );
}

/** CAJ-01 · Los costos administrativos y de publicidad de un mes, por tienda (administradores). */
export function CostosDelMes({ inicial, hoy, alCerrar }: { inicial: string; hoy: string; alCerrar: () => void }) {
  const [mes, setMes] = useState(inicial);
  const costos = useCostosDelMes(mes);
  return (
    <Dialogo titulo="Costos del mes" alCerrar={alCerrar} ancho>
      <p className="pequeno">
        El total de todo el mes en cada tienda, aunque no haya terminado. A un periodo que no cubre el mes entero le toca su parte por días.
      </p>
      <CampoLista etiqueta="Mes" value={mes} onChange={(e) => setMes(e.target.value)}>
        {meses(hoy).map((m) => (
          <option key={m.valor} value={m.valor}>
            {m.texto}
          </option>
        ))}
      </CampoLista>
      {costos.isPending && <p className="cargando">Cargando…</p>}
      {costos.error && (
        <div className="aviso" role="alert">
          {mensajeDeError(costos.error)}
        </div>
      )}
      {costos.data?.tiendas.length === 0 && <p className="vacio">Todavía no hay tiendas: se crean al conectar una cuenta de Dropi.</p>}
      {costos.data?.tiendas.map((t) => (
        <CostosDeUnaTienda key={`${mes}:${t.tienda_id}`} tienda={t} mes={mes} />
      ))}
      <div className="acciones">
        <button type="button" className="boton" onClick={alCerrar}>
          Cerrar
        </button>
      </div>
    </Dialogo>
  );
}
