import { PAIS_DE_LAS_CIUDADES, type TransportadoraDeEmpresa, type TransportadoraElegida } from './consultas';

/** Las de la lista de la empresa que se pueden elegir en una ciudad u oficina: de Colombia y activas. */
export function disponibles(deLaEmpresa: TransportadoraDeEmpresa[]): TransportadoraDeEmpresa[] {
  return deLaEmpresa.filter((t) => t.pais === PAIS_DE_LAS_CIUDADES && t.activa);
}

/** Las transportadoras de la lista de la empresa y la que ya tenía el registro, aunque ya no se pueda elegir. */
export function OpcionesDeTransportadoras({
  deLaEmpresa,
  elegida,
}: {
  deLaEmpresa: TransportadoraDeEmpresa[];
  elegida?: TransportadoraElegida | null;
}) {
  const lista = disponibles(deLaEmpresa);
  const vieja = elegida && !lista.some((t) => t.id === elegida.id) ? elegida : null;
  const desactivada = vieja && deLaEmpresa.some((t) => t.id === vieja.id);
  return (
    <>
      {lista.map((t) => (
        <option key={t.id} value={t.id}>
          {t.nombre}
        </option>
      ))}
      {vieja && (
        <option value={vieja.id}>
          {vieja.nombre} ({desactivada ? 'desactivada' : 'ya no está en la lista de la empresa'})
        </option>
      )}
    </>
  );
}

/** La nota de la empresa sobre la transportadora elegida, para mostrarla junto al campo. */
export function notaDe(deLaEmpresa: TransportadoraDeEmpresa[], id: number): string | undefined {
  return deLaEmpresa.find((t) => t.id === id)?.nota ?? undefined;
}
