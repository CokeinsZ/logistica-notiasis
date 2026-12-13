# Módulo `pedidos`

Los pedidos de cada empresa: sus líneas, los estados de origen con su grupo, el historial de cambios de grupo, la
búsqueda, las listas por grupos y fechas y su descarga en CSV o Excel (PED-01 a PED-11). **No conoce Dropi**:
[`dropi`](../dropi/README.md) le entrega los pedidos ya traducidos.

Sigue la plantilla de [`envios`](../envios/README.md): capas, reglas y cómo agregar un caso de uso.

## Qué tiene

| | |
|---|---|
| Esquema | `fuente` (una por cuenta de Dropi, con su país), `estado_externo` (por país, con su grupo), `pedido`, `linea`, `historial_estado`, `retencion` (hasta qué día se borraron los pedidos de la empresa) |
| Funciones | `pedidos.buscar` (`SECURITY DEFINER`, siempre dentro de `nucleo.empresa_actual()`, [ADR 0010](../../../docs/decisiones/0010-jit-off-y-busqueda-security-definer.md)); triggers que copian el grupo del estado al pedido y lo propagan cuando cambia |
| Fachada (`api.rs`) | `registrar` (una página de pedidos), `para_gestion` y `en_seguimiento` (los pedidos en novedad u oficina, con desde cuándo están en su grupo: GES-18, GES-19), `retirar_ausentes` (regla del 70 %), `guardados_por_dia`, `crear_fuente`, `renombrar_fuente`, `ubicar` y `relacionar_producto` (PED-08, cuando cambia el catálogo); para el [borrado mensual](../../../docs/borrado-mensual.md), `para_borrar`, `borrar` y `borrados_hasta`; y `direcciones_con` (ENV-09): las direcciones con una frase («reclama en oficina»), agrupadas con su lugar, transportadora, cuántos pedidos y el último, para que `envios` cuente los usos de sus oficinas y proponga otras. Corren en la transacción de quien llama EMP-19: `exportar` (fuentes, estados, pedidos, líneas, historial y retención en CSV). |
| Casos de uso | `aplicacion/mod.rs`: buscar, listar por páginas y exportar (PED-10, PED-11), ficha (con el historial del cliente, CLI-02: cuántos pedidos tiene por grupo y los 20 más recientes, reconocido por su celular), estados y su grupo, productos sin catálogo |
| Dominio | `dominio/exportacion.rs`: el CSV y el XLSX de la descarga (un ZIP mínimo con `flate2`, sin dependencias de hojas de cálculo) |
| Otros módulos | La zona de la empresa para la hora de cada pedido en la descarga (`configuracion::api::zona_horaria`) |
| Rutas | `GET /pedidos?q=&grupos=&desde=&hasta=&cursor=` · `GET /pedidos/exportacion.csv` · `GET /pedidos/exportacion.xlsx` · `GET /pedidos/{id}` · `GET /pedidos/productos-sin-catalogo` · `GET /estados-dropi` · `PUT /estados-dropi/{id}` |
| Pantalla | `frontend/src/modulos/pedidos/`: búsqueda y ficha en `/app/pedidos` (quien gestiona pedidos abre también la ficha de gestión, que pone la app para no depender de `gestion`), la lista de una tarjeta del tablero con su descarga (`ListaDePedidos` y `FichaPedido` se exportan para `reportes`), estados en `/app/estados`, productos sin catálogo en `/app/productos` |

Quién puede qué:

- **`ver_pedidos` o `gestionar_pedidos`**: busca, lista y abre la ficha.
- **`exportar`** (además): descarga las listas.
- **`ver_clientes`**: además ve nombre, celular, dirección y notas.
- **`ver_valores`**: además ve los montos.
- **Administrador**: decide el grupo de cada estado.
- **`gestionar_productos`**: ve los productos sin catálogo.

## Reglas propias

1. **Registrar es idempotente**: un pedido que llega igual no se toca (ni su `sincronizado_en`); uno que cambió
   se actualiza y, si cambió de grupo, queda en el historial.
2. **Cada pedido lleva lo de su cuenta**: `moneda` y montos en la unidad menor de esa moneda, y `fecha_creacion`
   en la zona horaria de la cuenta ([ADR 0014](../../../docs/decisiones/0014-varios-paises.md)). Nunca se suman
   montos de monedas distintas.
3. **El grupo de un estado lo decide la empresa**:
   - llega con el grupo que sugieren las reglas (`dominio/grupo.rs`);
   - un administrador puede asignarle otro, que se propaga a sus pedidos sin tocar los de otra empresa;
   - el historial no cambia por eso, porque no es un cambio en el origen.
4. **Nada se borra solo**: un pedido que Dropi ya no trae se marca `retirado_en` y sale de listas y búsquedas.
   Si vuelve a llegar, deja de estar retirado. Los pedidos se borran solo con el [borrado mensual](../../../docs/borrado-mensual.md): con
   su historial y sus líneas, y la empresa recuerda hasta qué día (`retencion`). Desde entonces, `registrar`
   ignora los pedidos creados hasta ese día (en la zona de la cuenta), para no volver a traerlos. Un candado
   consultivo por empresa (compartido al registrar, exclusivo al borrar) evita que una sincronización a medias
   meta uno mientras se borra.
5. **La novedad** (GES-18): lo que reporta la transportadora en una novedad (`novedad`, hasta 300 caracteres) llega
   con el pedido. Es un dato personal (puede traer el nombre del cliente): nunca en logs ni en la auditoría, y se
   borra con el pedido. Dropi lo deja después de solucionada: `gestion` lo muestra solo mientras está en novedad.
6. **Clientes y productos por su fachada**: el cliente se reconoce con `clientes::api::identificar`; las líneas,
   con el catálogo de `productos` (por el ID de Dropi o por el nombre).
7. **Búsqueda y listas** (PED-07, PED-10):
   - solo con `q`, la búsqueda: hasta 100, con `pedidos.buscar` y sus índices de trigramas;
   - con grupos o fechas (o sin nada), la lista: del más nuevo al más viejo, de 100 en 100 con un cursor
     (`{microsegundos}_{id}`) y el total en la primera página. `q` la filtra con las mismas reglas que la
     búsqueda (sin los trigramas: con la RLS no se pueden usar; filtra lo de los grupos y los días).
8. **Descargas** (PED-11):
   - las mismas columnas que el «Descargar Excel» anterior;
   - hasta 20.000 pedidos (si son más, `422 demasiados_pedidos`);
   - los datos de los clientes y los valores, según permiso, como en pantalla;
   - el CSV lleva BOM y `;` para que Excel lo abra en español, y un apóstrofo delante de lo que empieza por `=`,
     `+`, `-`, `@`, tabulador o retorno (inyección de fórmulas, OWASP); en el XLSX todo el texto va como texto;
   - cada descarga queda en la auditoría con el filtro y cuántos pedidos, sin el texto buscado (puede ser un
     nombre o un celular).

## Pruebas

```bash
cargo test -p pedidos                   # grupos sugeridos, líneas, regla del 70 % y casos de uso con dobles
cargo test -p app --test pedidos        # con PostgreSQL: registro, historial, grupos de los estados, retiro,
                                        # búsqueda aislada por empresa, listas por páginas, descargas y
                                        # productos sin catálogo
```
