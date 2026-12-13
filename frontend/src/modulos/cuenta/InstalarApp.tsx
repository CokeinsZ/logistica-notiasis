import { useState } from 'react';

import { abiertaInstalada, esIos, useInstalacion } from '@compartido/instalacion';

/** OPS-05 · Instalar la app en el celular (o el computador) para abrirla desde la pantalla de inicio. */
export function InstalarApp() {
  const { disponible, instalar } = useInstalacion();
  const [estado, setEstado] = useState<'abierta' | 'instalada' | null>(() => (abiertaInstalada() ? 'abierta' : null));
  return (
    <section className="tarjeta" aria-labelledby="titulo-instalar">
      <h3 id="titulo-instalar">La app en tu celular</h3>
      {estado === 'abierta' && <p>Ya la estás usando instalada.</p>}
      {estado === 'instalada' && <p role="status">Listo: la encuentras en la pantalla de inicio.</p>}
      {estado === null && (
        <>
          <p>Instálala para abrirla desde la pantalla de inicio, en su propia ventana, sin buscar la página.</p>
          {disponible ? (
            <button
              type="button"
              className="boton primario"
              onClick={async () => {
                if (await instalar()) setEstado('instalada');
              }}
            >
              Instalar la app
            </button>
          ) : esIos() ? (
            <p className="pequeno">
              En el iPhone: ábrela en Safari, toca Compartir (el cuadro con la flecha hacia arriba) y luego «Agregar a
              inicio».
            </p>
          ) : (
            <p className="pequeno">
              Si no ves el botón, abre el menú del navegador (⋮) y toca «Instalar app» o «Agregar a la pantalla de
              inicio».
            </p>
          )}
        </>
      )}
    </section>
  );
}
