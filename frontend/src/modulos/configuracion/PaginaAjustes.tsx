import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useEffect, useState, type SubmitEvent } from 'react';

import { ErrorApi, api, datos, empresaElegida } from '@compartido/api/cliente';
import type { components } from '@compartido/api/esquema';
import { Campo, Mensaje } from '@compartido/ui';
import { useEmpresa } from '@modulos/cascaron';

import { ExportarDatos } from './ExportarDatos';

type Ajustes = components['schemas']['AjustesCuerpo'];

const ALERTAS: { clave: keyof Ajustes; texto: string }[] = [
  { clave: 'alerta_precio', texto: 'Precio distinto al del catálogo' },
  { clave: 'alerta_direccion', texto: 'Dirección incompleta' },
  { clave: 'alerta_otro_pedido', texto: 'El cliente tiene otro pedido activo' },
  { clave: 'alerta_historial_cliente', texto: 'Historial del cliente (devoluciones, cancelaciones)' },
  { clave: 'alerta_cantidad', texto: 'Cantidad inusual' },
];

/** CFG-01 · Ajustes de la empresa. Todos los ven; solo los administradores los cambian. Abajo, el propietario
 * descarga todos los datos de la empresa (EMP-19). */
export function PaginaAjustes() {
  const { empresa, esAdministrador } = useEmpresa();
  const consultas = useQueryClient();
  const guardados = useQuery({
    queryKey: ['configuracion', empresaElegida()],
    queryFn: async () => datos(await api.GET('/api/v1/configuracion')),
  });
  const [ajustes, setAjustes] = useState<Ajustes | null>(null);
  useEffect(() => {
    if (guardados.data) setAjustes(guardados.data);
  }, [guardados.data]);
  const guardar = useMutation({
    mutationFn: async (cuerpo: Ajustes) => datos(await api.PUT('/api/v1/configuracion', { body: cuerpo })),
    onSuccess: (nuevos) => {
      consultas.setQueryData(['configuracion', empresaElegida()], nuevos);
      setAjustes(nuevos);
    },
  });
  if (!ajustes) return <p className="cargando">Cargando los ajustes…</p>;
  const de = (campo: string) => (guardar.error instanceof ErrorApi ? guardar.error.campo(campo) : undefined);
  const numero = (clave: keyof Ajustes) => (e: React.ChangeEvent<HTMLInputElement>) =>
    setAjustes({ ...ajustes, [clave]: e.target.value === '' ? null : Number(e.target.value) });
  const enviar = (evento: SubmitEvent) => {
    evento.preventDefault();
    guardar.mutate(ajustes);
  };
  return (
    <>
      <form onSubmit={enviar} aria-labelledby="titulo-ajustes">
        <h2 id="titulo-ajustes">Ajustes de la empresa</h2>
        {!esAdministrador && <p className="aviso">Solo los administradores pueden cambiar los ajustes.</p>}
        <fieldset className="tarjeta" disabled={!esAdministrador}>
          <Campo etiqueta="El día empieza a las" type="time" value={ajustes.horario_dia_inicio}
            onChange={(e) => setAjustes({ ...ajustes, horario_dia_inicio: e.target.value })} error={de('horario_dia_inicio')} />
          <Campo etiqueta="El día termina a las" type="time" value={ajustes.horario_dia_fin}
            onChange={(e) => setAjustes({ ...ajustes, horario_dia_fin: e.target.value })} error={de('horario_dia_fin')} />
          <Campo etiqueta="Monto del anticipo ($)" type="number" min={0} step={500} value={ajustes.monto_anticipo}
            onChange={numero('monto_anticipo')} error={de('monto_anticipo')} />
          <Campo etiqueta="Minutos para que Dropi refleje una marca" ayuda="Si Dropi sigue sin reflejar una marca después de este tiempo, a quien marcó le llega un aviso."
            type="number" min={5} max={1440} value={ajustes.minutos_espera_reflejo} onChange={numero('minutos_espera_reflejo')} error={de('minutos_espera_reflejo')} />
          <fieldset className="permisos">
            <legend>Alertas de Mi día y de la ficha</legend>
            <p className="pequeno">Las marcas de un cliente (requiere anticipo, fraude…) salen siempre.</p>
            {ALERTAS.map(({ clave, texto }) => (
              <label key={clave}>
                <input type="checkbox" checked={Boolean(ajustes[clave])} onChange={(e) => setAjustes({ ...ajustes, [clave]: e.target.checked })} />
                {texto}
              </label>
            ))}
          </fieldset>
          <Campo etiqueta="Cantidad inusual: desde cuántas unidades" type="number" min={2} max={100} value={ajustes.cantidad_inusual}
            onChange={numero('cantidad_inusual')} error={de('cantidad_inusual')} />
          {esAdministrador && (
            <button type="submit" className="enviar" disabled={guardar.isPending}>
              {guardar.isPending ? 'Guardando…' : 'Guardar ajustes'}
            </button>
          )}
          <Mensaje error={guardar.error} exito={guardar.isSuccess ? 'Ajustes guardados.' : null} />
        </fieldset>
      </form>
      {empresa?.es_propietario && <ExportarDatos />}
    </>
  );
}
