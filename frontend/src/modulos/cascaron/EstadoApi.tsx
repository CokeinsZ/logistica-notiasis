import { useQuery } from '@tanstack/react-query';

import { api } from '@compartido/api/cliente';

/** Indica si la API y la base de datos responden (se revisa cada 30 segundos). */
export function EstadoApi() {
  const { data: lista } = useQuery({
    queryKey: ['salud'],
    queryFn: async () => {
      const { response } = await api.GET('/api/salud/lista');
      return response.ok;
    },
    refetchInterval: 30_000,
    retry: false,
  });
  if (lista === undefined) return null;
  return (
    <span className="estado-api" data-estado={lista ? 'conectado' : 'sin-conexion'} role="status">
      {lista ? 'Conectado' : 'Sin conexión'}
    </span>
  );
}
