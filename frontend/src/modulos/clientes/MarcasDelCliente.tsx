import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useState, type SubmitEvent } from 'react';

import { ErrorApi } from '@compartido/api/cliente';
import { fechaYHora } from '@compartido/formato/fecha';
import { CampoArea, CampoLista, Mensaje } from '@compartido/ui';

import { marcarCliente, quitarMarca, useMarcasDelCliente } from './consultas';
import { MARCAS, marcaDe, type TipoDeMarca } from './textos';

/** CLI-04 · Las marcas del cliente de un pedido: lo que el equipo debe saber antes de confirmarle. Quien gestiona
 * pedidos lo marca (una vez por tipo, con el motivo); quita una marca quien la puso o un administrador. Salen como
 * alerta en Mi día y en la ficha de todos sus pedidos (GES-14). */
export function MarcasDelCliente({ cliente, gestiona }: { cliente: number; gestiona: boolean }) {
  const consultas = useQueryClient();
  const marcas = useMarcasDelCliente(cliente);
  const [abierto, setAbierto] = useState(false);
  const [tipo, setTipo] = useState<TipoDeMarca | ''>('');
  const [motivo, setMotivo] = useState('');
  // Las alertas de Mi día y de la ficha también cambian (los demás las reciben en vivo).
  const recargar = () => {
    for (const clave of ['clientes', 'mi-dia', 'gestion']) void consultas.invalidateQueries({ queryKey: [clave] });
  };
  const marcar = useMutation({
    mutationFn: () => marcarCliente(cliente, tipo as TipoDeMarca, motivo),
    onSuccess: () => {
      setAbierto(false);
      setTipo('');
      setMotivo('');
      recargar();
    },
  });
  const quitar = useMutation({ mutationFn: (id: number) => quitarMarca(cliente, id), onSuccess: recargar });
  const lista = marcas.data ?? [];
  const libres = MARCAS.filter((m) => !lista.some((x) => x.tipo === m.tipo));
  const de = (campo: string) => (marcar.error instanceof ErrorApi ? marcar.error.campo(campo) : undefined);
  const enviar = (evento: SubmitEvent) => {
    evento.preventDefault();
    marcar.mutate();
  };
  const titulo = `marcas-${cliente}`;
  return (
    <section aria-labelledby={titulo}>
      <h4 id={titulo}>Marcas del cliente</h4>
      {marcas.isPending && <p className="cargando">Cargando…</p>}
      <Mensaje error={marcas.error} />
      {marcas.data && lista.length === 0 && (
        <p className="pequeno">Sin marcas. Márcalo si las demás deben saber algo antes de confirmarle.</p>
      )}
      {lista.length > 0 && (
        <ul className="lista" aria-label="Marcas del cliente">
          {lista.map((m) => {
            const marca = marcaDe(m.tipo);
            return (
              <li key={m.id} className={`registro marca-cliente ${marca.clase}`}>
                <div>
                  <strong>
                    {marca.icono} {marca.texto}
                  </strong>
                  : {m.motivo}
                </div>
                <div className="pequeno">
                  {m.creada_por_nombre} · {fechaYHora(m.creada_en)}
                </div>
                {m.se_puede_quitar && (
                  <button
                    type="button"
                    className="boton"
                    disabled={quitar.isPending}
                    onClick={() => quitar.mutate(m.id)}
                    aria-label={`Quitar la marca «${marca.texto}»`}
                  >
                    Quitar
                  </button>
                )}
              </li>
            );
          })}
        </ul>
      )}
      <Mensaje error={quitar.error} />
      {gestiona && libres.length > 0 && !abierto && (
        <button type="button" className="boton" onClick={() => setAbierto(true)}>
          🏷 Marcar al cliente
        </button>
      )}
      {gestiona && abierto && (
        <form onSubmit={enviar} aria-label="Marcar al cliente">
          <CampoLista etiqueta="Marca" value={tipo} required onChange={(e) => setTipo(e.target.value as TipoDeMarca)} error={de('tipo')}>
            <option value="">Elige una</option>
            {libres.map((m) => (
              <option key={m.tipo} value={m.tipo}>
                {m.icono} {m.texto}
              </option>
            ))}
          </CampoLista>
          <CampoArea
            etiqueta="Por qué"
            ayuda="Lo leen las demás antes de llamar."
            value={motivo}
            minLength={3}
            maxLength={500}
            required
            placeholder={tipo ? marcaDe(tipo).ejemplo : ''}
            onChange={(e) => setMotivo(e.target.value)}
            error={de('motivo')}
          />
          <div className="acciones">
            <button type="submit" className="boton primario" disabled={marcar.isPending}>
              {marcar.isPending ? 'Marcando…' : 'Marcar'}
            </button>
            <button
              type="button"
              className="boton"
              onClick={() => {
                setAbierto(false);
                marcar.reset();
              }}
            >
              Cancelar
            </button>
          </div>
          <Mensaje error={marcar.error} />
        </form>
      )}
    </section>
  );
}
