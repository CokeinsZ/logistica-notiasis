// Módulo de pedidos: búsqueda y ficha (PED-05, PED-07), los estados de Dropi con su grupo (PED-04), los
// productos que llegan sin estar en el catálogo (PED-08), el historial del cliente (CLI-02) y la lista de una
// tarjeta del tablero con su descarga (PED-10, PED-11).
export { PaginaPedidos } from './PaginaPedidos';
export { ListaDePedidos } from './ListaDePedidos';
export { FichaPedido } from './FichaPedido';
export { PaginaEstados } from './PaginaEstados';
// Fase 12: los motivos de novedad y sus reglas (NOV-01), en la página «Motivos».
export { MotivosDeNovedad } from './MotivosDeNovedad';
export { ProductosSinCatalogo } from './ProductosSinCatalogo';
export { HistorialDelCliente, HistorialDelClienteDelPedido } from './HistorialDelCliente';
export { actualizarDeDropi, type FiltroDeLista, type GrupoEstado, type ProductoSinCatalogo } from './consultas';
export { claseDeGrupo, GRUPOS, textoDeGrupo } from './grupos';
