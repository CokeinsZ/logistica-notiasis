import { MutationCache, QueryCache, QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createBrowserRouter, Navigate, Outlet } from 'react-router';
import { RouterProvider } from 'react-router/dom';

import { ErrorApi, esSinSesion } from '@compartido/api/cliente';
import { alPerderLaSesion, PaginaEnlace, PaginaEntrar, PaginaUnirse } from '@modulos/acceso';
import { PaginaAuditoria } from '@modulos/auditoria';
import { Cascaron, Inicio, NoEncontrada, PaginaElegirEmpresa, Permitida, ProveedorEmpresa, ProveedorTienda, RequiereSesion } from '@modulos/cascaron';
import { PaginaAjustes } from '@modulos/configuracion';
import { PaginaCuenta } from '@modulos/cuenta';
import { PaginaDropi } from '@modulos/dropi';
import { PaginaEnvios } from '@modulos/envios';
import { PaginaEquipo } from '@modulos/equipo';
import { FichaGestion, PaginaEtiquetas, PaginaMiDia, PaginaMotivos, PaginaPorPasar, PaginaReparto, PaginaSeguimiento } from '@modulos/gestion';
import { PaginaPlantillas } from '@modulos/notificaciones';
import { MotivosDeNovedad, PaginaEstados, PaginaPedidos } from '@modulos/pedidos';
import { PaginaPlataforma } from '@modulos/plataforma';
import { PaginaProductos } from '@modulos/productos';
import { PaginaCalculadora, PaginaDesempeno, PaginaLogistica, PaginaNovedades, PaginaReporte, PaginaTablero } from '@modulos/reportes';

/** La API dejó de responderle a la persona: lo que ya estaba en la pantalla no se queda ahí.
 * - 401: se cerró su sesión (la bloquearon, empezó su pausa activa o venció) → a entrar, sin nada a la vista.
 * - 403 `pausa_activa` o 404 `empresa_no_encontrada`: es solo esa empresa (tiene otra donde trabajar, o la
 *   inhabilitaron) → el selector dice cómo está y las pantallas de esa empresa se quitan (EMP-21, EMP-05). */
function alFallar(error: unknown) {
  if (!(error instanceof ErrorApi)) return;
  if (esSinSesion(error)) {
    if (error.codigo !== 'credenciales_invalidas') alPerderLaSesion(consultas, error);
  } else if (['pausa_activa', 'empresa_no_encontrada'].includes(error.codigo)) {
    void consultas.invalidateQueries({ queryKey: ['mis-empresas'] });
  }
}

// Datos al día como hoy (ADR 0007): cada 3 minutos con la pestaña visible, además de los cambios en
// vivo. Un error 4xx no se reintenta (no va a cambiar).
const consultas: QueryClient = new QueryClient({
  queryCache: new QueryCache({ onError: alFallar }),
  mutationCache: new MutationCache({ onError: alFallar }),
  defaultOptions: {
    queries: {
      staleTime: 60_000,
      refetchInterval: 180_000,
      refetchIntervalInBackground: false,
      retry: (intentos, error) => !(error instanceof ErrorApi && error.estado < 500) && intentos < 1,
    },
  },
});

const enrutador = createBrowserRouter([
  { path: '/acceso', element: <PaginaEntrar /> },
  { path: '/acceso/enlace', element: <PaginaEnlace /> },
  { path: '/unirse', element: <PaginaUnirse /> },
  {
    path: '/app',
    element: (
      <RequiereSesion>
        <ProveedorEmpresa>
          <ProveedorTienda>
            <Outlet />
          </ProveedorTienda>
        </ProveedorEmpresa>
      </RequiereSesion>
    ),
    children: [
      {
        element: <Cascaron />,
        children: [
          { index: true, element: <Inicio /> },
          { path: 'mi-dia', element: <Permitida seccion="mi-dia"><PaginaMiDia /></Permitida> },
          { path: 'por-pasar', element: <Permitida seccion="por-pasar"><PaginaPorPasar /></Permitida> },
          { path: 'seguimiento', element: <Permitida seccion="seguimiento"><PaginaSeguimiento /></Permitida> },
          { path: 'reparto', element: <Permitida seccion="reparto"><PaginaReparto /></Permitida> },
          { path: 'pedidos', element: <Permitida seccion="pedidos"><PaginaPedidos FichaDeGestion={FichaGestion} /></Permitida> },
          { path: 'tablero', element: <Permitida seccion="tablero"><PaginaTablero /></Permitida> },
          { path: 'desempeno', element: <Permitida seccion="desempeno"><PaginaDesempeno /></Permitida> },
          { path: 'calculadora', element: <Permitida seccion="calculadora"><PaginaCalculadora /></Permitida> },
          { path: 'novedades', element: <Permitida seccion="novedades"><PaginaNovedades /></Permitida> },
          { path: 'logistica', element: <Permitida seccion="logistica"><PaginaLogistica /></Permitida> },
          { path: 'reporte', element: <Permitida seccion="reporte"><PaginaReporte /></Permitida> },
          { path: 'dropi', element: <Permitida seccion="dropi"><PaginaDropi /></Permitida> },
          { path: 'estados', element: <Permitida seccion="estados"><PaginaEstados /></Permitida> },
          { path: 'envios', element: <Permitida seccion="envios"><PaginaEnvios /></Permitida> },
          // Así se llamaba en la fase 1: los enlaces guardados siguen sirviendo.
          { path: 'transportadoras', element: <Navigate to="/app/envios" replace /> },
          { path: 'productos', element: <Permitida seccion="productos"><PaginaProductos /></Permitida> },
          { path: 'equipo', element: <Permitida seccion="equipo"><PaginaEquipo /></Permitida> },
          { path: 'ajustes', element: <Permitida seccion="ajustes"><PaginaAjustes /></Permitida> },
          { path: 'plantillas', element: <Permitida seccion="plantillas"><PaginaPlantillas /></Permitida> },
          { path: 'etiquetas', element: <Permitida seccion="etiquetas"><PaginaEtiquetas /></Permitida> },
          {
            path: 'motivos',
            element: (
              <Permitida seccion="motivos">
                <PaginaMotivos />
                <MotivosDeNovedad />
              </Permitida>
            ),
          },
          { path: 'auditoria', element: <Permitida seccion="auditoria"><PaginaAuditoria /></Permitida> },
          { path: 'cuenta', element: <PaginaCuenta /> },
          { path: 'plataforma', element: <Permitida seccion="plataforma"><PaginaPlataforma /></Permitida> },
          { path: 'elegir-empresa', element: <PaginaElegirEmpresa /> },
          { path: '*', element: <NoEncontrada /> },
        ],
      },
    ],
  },
  { path: '*', element: <Navigate to="/app/" replace /> },
]);

export function Aplicacion() {
  return (
    <QueryClientProvider client={consultas}>
      <RouterProvider router={enrutador} />
    </QueryClientProvider>
  );
}
