import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useRef } from 'react';
import { useNavigate } from 'react-router';

import { api, datos } from '@compartido/api/cliente';
import { fechaYHora } from '@compartido/formato/fecha';

/** NOT-05 · Avisos de la persona (los de su empresa y los de plataforma), con su contador. */
export function Avisos({ empresa }: { empresa: number | null }) {
  const dialogo = useRef<HTMLDialogElement>(null);
  const navegar = useNavigate();
  const consultas = useQueryClient();
  const avisos = useQuery({
    queryKey: ['avisos', empresa],
    queryFn: async () => datos(await api.GET('/api/v1/avisos')),
  });
  const leido = useMutation({
    mutationFn: async (id: number) => datos(await api.POST('/api/v1/avisos/{id}/leido', { params: { path: { id } } })),
    onSuccess: () => consultas.invalidateQueries({ queryKey: ['avisos'] }),
  });
  const lista = avisos.data ?? [];
  const sinLeer = lista.filter((a) => !a.leido).length;
  const abrir = (id: number, enlace: string | null | undefined, yaLeido: boolean) => {
    if (!yaLeido) leido.mutate(id);
    dialogo.current?.close();
    if (enlace) void navegar(enlace);
  };
  return (
    <>
      <button
        type="button"
        className="boton-claro"
        onClick={() => dialogo.current?.showModal()}
        aria-label={sinLeer ? `Avisos: ${sinLeer} sin leer` : 'Avisos'}
      >
        🔔{sinLeer > 0 && <span className="contador">{sinLeer}</span>}
      </button>
      <dialog ref={dialogo} className="dialogo" aria-labelledby="titulo-avisos">
        <h3 id="titulo-avisos">Avisos</h3>
        {lista.length === 0 && <p className="vacio">No tienes avisos.</p>}
        <ul className="lista">
          {lista.map((aviso) => (
            <li key={aviso.id} className="registro">
              <button type="button" className="enlace" onClick={() => abrir(aviso.id, aviso.enlace, aviso.leido)}>
                {aviso.leido ? aviso.titulo : <strong>{aviso.titulo}</strong>}
              </button>
              {aviso.detalle && <div className="pequeno">{aviso.detalle}</div>}
              <div className="pequeno">{fechaYHora(aviso.creado_en)}</div>
            </li>
          ))}
        </ul>
        <div className="acciones">
          <button type="button" className="boton" onClick={() => dialogo.current?.close()}>
            Cerrar
          </button>
        </div>
      </dialog>
    </>
  );
}
