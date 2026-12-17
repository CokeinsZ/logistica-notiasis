// Módulo de productos: productos con sus IDs de Dropi y precios por cantidad (PRO-01 a PRO-03) y
// proveedores (PRO-05).
export { useProductos, type Producto } from './consultas';
export {
  ElegirProductos,
  nombreDeProducto,
  type ProductoParaElegir,
  type TextosDeElegirProductos,
} from './ElegirProductos';
export { PaginaProductos } from './PaginaProductos';
