# Módulo `productos`

Productos de cada empresa: IDs de Dropi, precios por cantidad con vigencia y proveedores (PRO-01 a PRO-03,
PRO-05). Con los IDs o el nombre se reconocen los productos de los pedidos (fase 4) y con los precios se revisa
el valor de cada pedido (fase 5). El costo (PRO-06) llega en la fase 9.

Sigue la plantilla de [`envios`](../envios/README.md): capas, reglas y cómo agregar un caso de uso.

| | |
|---|---|
| Esquema | `productos`: `producto`, `id_externo` (IDs de Dropi), `precio` (por cantidad, con `vigencia daterange`) y `proveedor`. Todas de una empresa, con RLS |
| Funciones | `productos.precio_en(producto, cantidad, fecha)`: el precio que regía ese día (para la alerta de precio) |
| Casos de uso | `aplicacion/productos.rs` (PRO-01 a PRO-03) y `aplicacion/proveedores.rs` (PRO-05) |
| Rutas | `GET·POST /productos` · `PUT /productos/{id}` · `GET /productos/{id}/precios` · `GET·POST /proveedores` · `PUT /proveedores/{id}` |
| Exportación (EMP-19) | `api::exportar`: proveedores, productos, IDs de Dropi y precios en CSV |
| Pantalla | `frontend/src/modulos/productos/`, en `/app/productos` |

## Reglas del módulo

- **Quién**: ven los productos quienes tienen `gestionar_pedidos` (para confirmar) o `gestionar_productos`. Los
  cambian, y ven los proveedores y los productos desactivados, solo quienes tienen `gestionar_productos`.
- **Nombres**: únicos por empresa sin tildes ni mayúsculas (`producto_nombre_uk`, `proveedor_nombre_uk`).
- **IDs de Dropi**: un ID es de un solo producto de la empresa. Si ya es de otro, 409 `id_dropi_repetido` con el
  nombre de ese producto, y nada se guarda. Otra empresa sí puede tener el mismo ID: el catálogo de Dropi de un
  país es uno solo. Los IDs son **por país** (el mismo número puede ser otro producto en otro país). Mientras
  solo se ofrezca Colombia, la llave es `(empresa_id, id_externo)`; antes de habilitar otro país, pasa a
  `(empresa_id, pais, id_externo)` ([ADR 0014](../../../docs/decisiones/0014-varios-paises.md#cómo-quedó-en-la-fase-4)).
- **Precios**: `PUT /productos/{id}` trae la lista completa de IDs y precios. Un precio que cambia o se quita
  termina ayer, y el nuevo rige desde hoy (fecha de Bogotá). Si el precio que cambia empezó hoy, se reemplaza:
  fue una corrección. Los que no cambian conservan su fecha. `GET /productos/{id}/precios` da el historial.
- **No se borran**: productos y proveedores se desactivan (`activo: false`), porque los pedidos y los productos
  los nombran. Un proveedor desactivado no se puede elegir, pero los productos que ya lo tenían lo conservan.
- **Ediciones concurrentes**: con `version`, como en todo el sistema (409 `registro_cambiado`).
- **Auditoría** (`producto.creado`, `producto.editado`, `producto.desactivado`, `proveedor.*`) y aviso en vivo
  con el tema `productos`.

## Pruebas

```bash
cargo test -p productos                   # dominio y casos de uso con dobles
cargo test -p app --test productos        # con PostgreSQL (la base de `make dev` y `.env` cargado)
```
