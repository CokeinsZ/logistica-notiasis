# Módulo `pedidos`

Los pedidos de cada empresa: sus líneas, los estados de origen con su grupo, el historial de cambios de grupo, la
búsqueda, las listas por grupos y fechas y su descarga en CSV o Excel (PED-01 a PED-11). **No conoce Dropi**:
[`dropi`](../dropi/README.md) le entrega los pedidos ya traducidos.

Sigue la plantilla de [`envios`](../envios/README.md): capas, reglas y cómo agregar un caso de uso.

## Qué tiene

| | |
|---|---|
| Esquema | `fuente` (una por cuenta de Dropi, con su país), `estado_externo` (por país, con su grupo), `pedido` (desde la fase 11, con `con_recaudo`), `linea` (con su `costo`, DIN-01), `dinero` (lo que dijo el origen al pedir el pedido completo, DIN-03), `momentos` (cuándo se confirmó, salió, se entregó y se devolvió cada pedido según su historial en el origen, LOG-02), `novedad` y `motivo_novedad` (cada novedad con su motivo y los motivos de la empresa con sus reglas, NOV-01), `historial_estado`, `retencion` (hasta qué día se borraron los pedidos de la empresa) |
| Funciones | `pedidos.buscar(texto, límite, fuente)` (`SECURITY DEFINER`, siempre dentro de `nucleo.empresa_actual()`, [ADR 0010](../../../docs/decisiones/0010-jit-off-y-busqueda-security-definer.md); con una fuente, solo sus pedidos); triggers que copian el grupo del estado al pedido y lo propagan cuando cambia; `pedidos.motivo_de_novedad(empresa, texto)` (el motivo de un texto con las reglas de la empresa) y `pedidos.sembrar_motivos_de_novedad(empresa)` (los de siempre, NOV-01) |
| Vistas publicadas | Para `reportes` y `cortes`, sin datos personales: `v_pedido`, `v_linea` (con el costo de cada unidad), `v_historial_estado`, `v_resumen_cliente`, `v_dinero` (el costo y la ganancia de cada pedido, fase 11), `v_momentos` (cuándo se confirmó, salió, se entregó y se devolvió, LOG-02), `v_novedad` (cada novedad sin su texto, con su motivo y su solución en el origen) y `v_motivo_novedad` (fase 12) y, para la tienda de trabajo, `v_fuente` (las tiendas) y `v_fuente_del_pedido` (la tienda de cada pedido, también de los retirados) |
| Fachada (`api.rs`) | Corren en la transacción de quien llama. Para `dropi`: `registrar` (una página de pedidos), `retirar_ausentes` (regla del 70 %), `guardados_por_dia` (la conciliación, DRO-08), `crear_fuente`, `renombrar_fuente` y, para la estrategia «detalle» (DIN-03), `sin_detalle`, `cuantos_sin_detalle` y `detalle_no_disponible` (desde la fase 12, también los que pasaron por novedad sin que se leyeran sus novedades). Para `app`, al crear una empresa: `sembrar_motivos_de_novedad`. Para `gestion`: `fuentes` (las tiendas, por país y nombre), `de_la_fuente` (de unos pedidos, los de una tienda: la tienda de trabajo), `pendientes`, `para_gestion`, `para_gestionar` (bloquea el pedido mientras se registra la gestión), `de_los_clientes` (GES-14), `en_seguimiento` (los pedidos en novedad u oficina, con desde cuándo están en su grupo: GES-18, GES-19), `historial` y `ultima_salida_de_pendiente` (GES-08). Para `productos` y `envios`: `ubicar`, `relacionar_producto` (PED-08, cuando cambia el catálogo) y `direcciones_con` (ENV-09: las direcciones con una frase, «reclama en oficina», agrupadas con su lugar, transportadora, cuántos pedidos y el último, para que `envios` cuente los usos de sus oficinas y proponga otras). Para el [borrado mensual](../../../docs/borrado-mensual.md): `para_borrar`, `borrar` y `borrados_hasta`. Para la operación: `creados_por_empresa` (OPS-03). EMP-19: `exportar` (fuentes, estados, pedidos, líneas, dinero, novedades, motivos de novedad, historial y retención en CSV). |
| Casos de uso | `aplicacion/mod.rs`: buscar, listar por páginas y exportar (PED-10, PED-11), ficha (con el historial del cliente, CLI-02: cuántos pedidos tiene por grupo y los 20 más recientes, reconocido por su celular), estados y su grupo, productos sin catálogo, las tiendas de la empresa (EMP-22); `aplicacion/motivos.rs`: los motivos de novedad (NOV-01) |
| Dominio | `dominio/exportacion.rs`: el CSV y el XLSX de la descarga (el XLSX con `plataforma::libro`, el mismo de los demás Excel); `dominio/momentos.rs`: los momentos de un pedido según su historial; `dominio/novedades.rs`: las novedades de un pedido según su historial y la validación de los motivos |
| Otros módulos | La zona de la empresa para la hora de cada pedido en la descarga (`configuracion::api::zona_horaria`) |
| Rutas | `GET /pedidos?q=&grupos=&desde=&hasta=&cursor=` · `GET /pedidos/exportacion.csv` · `GET /pedidos/exportacion.xlsx` · `GET /pedidos/{id}` · `GET /pedidos/productos-sin-catalogo` · `GET /estados-dropi` · `PUT /estados-dropi/{id}` · `GET /tiendas` · `GET·POST /novedades/motivos` · `PUT·DELETE /novedades/motivos/{id}` · `PUT /novedades/motivos-orden` · `GET /novedades/textos-sin-motivo` |
| Pantalla | `frontend/src/modulos/pedidos/`: búsqueda y ficha en `/app/pedidos` (quien gestiona pedidos abre también la ficha de gestión, que pone la app para no depender de `gestion`), la lista de una tarjeta del tablero con su descarga (`ListaDePedidos` y `FichaPedido` se exportan para `reportes`), estados en `/app/estados`, productos sin catálogo en `/app/productos` (con «Agregar» y «Agregar todos al catálogo», que guarda `productos`), los motivos de novedad en `/app/motivos` (`MotivosDeNovedad`, debajo de los de cancelación) |

Quién puede qué:

- **`ver_pedidos` o `gestionar_pedidos`**: busca, lista y abre la ficha.
- **`exportar`** (además): descarga las listas.
- **`ver_clientes`**: además ve nombre, celular, dirección y notas.
- **`ver_valores`**: además ve los montos.
- **Administrador**: decide el grupo de cada estado y los motivos de novedad (y ve los textos sin motivo).
- **`gestionar_productos`**: ve los productos sin catálogo.
- **Cualquier miembro**: ve las tiendas de la empresa (para elegir la de trabajo).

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
9. **La tienda de trabajo** (EMP-22): con una tienda elegida (`X-Notiasis-Tienda`, en el `ActorDeEmpresa`), la
   búsqueda, las listas, sus descargas (la auditoría dice de qué tienda) y los productos sin catálogo son solo de
   ella. La ficha de un pedido, con el historial del cliente, y los estados no cambian con la tienda.

10. **El dinero** (DIN-01 a DIN-03, fase 11; todo en la unidad menor de la moneda del pedido):
    - **Costo** de cada línea: lo que cobra el proveedor por cada unidad. Desde una lista llega el precio de hoy del
      producto: se guarda la primera vez que se ve la línea (también en un pedido que no cambió, si la línea no tenía)
      y no se cambia después. Desde el pedido completo llega el del día del pedido, que manda (`costo_del_pedido`).
      Al reemplazar las líneas de un pedido que cambió, cada una conserva el costo que tenía.
    - **Con recaudo** (`con_recaudo`): si el cliente paga al recibir; lo que no llega no borra lo que había.
    - **Lo del pedido completo** (`dinero`, uno por pedido): lo que gana la tienda si se entrega (puede ser negativo)
      y la comisión, cuándo se pidió y en qué grupo estaba. Se guarda aunque el pedido no haya cambiado. Si el origen
      no lo pudo dar, queda anotado sin ganancia (`detalle_no_disponible`).
    - **El aviso a las pantallas** (NOT-04): `registrar` avisa cuando cambia un pedido. Si solo guardó dinero, lo dice en
      `Registro::dinero_sin_avisar` y quien registra avisa una vez al terminar (`avisar`).
    - **Qué pedidos necesitan el detalle**: los que avanzaron (ni pendientes ni cancelados: de esos no se mueve dinero)
      y nunca se pidieron, y los que terminaron (entregados, devueltos o perdidos) en otro grupo que el que tenían
      cuando se pidió. También, una vez, los que se pidieron antes del 31/12/2026 y no tienen sus momentos (regla 12).
      Primero los que no tienen su dinero, luego los terminados y, entre iguales, los más nuevos.
    - **La ganancia** que usan los reportes (`v_dinero`): la exacta del origen o, mientras no llega, la estimada:
      total − costo × cantidad − flete, si todas las líneas tienen costo. Con el pedido de ejemplo de Dropi las dos dan
      lo mismo, salvo el medio peso del flete que se redondea.
    - Se borra con el pedido (en cascada).

11. **Las novedades** (NOV-01, fase 12): cada vez que un pedido entra en un estado del grupo novedad empieza una
    (`novedad`), con la hora, lo que reportó la transportadora (dato personal, como `pedido.novedad`: se borra con el
    pedido) y su motivo:
    - **Lo que se ve en las listas**: al entrar en novedad, una nueva con la hora del cambio y el texto que trae;
      mientras sigue en novedad, un texto nuevo es el de esa misma; un estado que soluciona la novedad (el origen lo
      dice: en Dropi, «NOVEDAD SOLUCIONADA») le pone la hora a la última.
    - **El historial del pedido completo** (la estrategia «detalle» de `dropi`) las reemplaza por las exactas
      (`del_historial`): los estados de novedad seguidos son una sola, con el último texto; la última sin texto toma el
      del pedido. Lo que ya había se cargó del historial de estados en la migración.
    - **El motivo**: el primero de la empresa, por su orden, que tenga alguna de sus palabras en el texto, sin contar
      mayúsculas ni tildes (`motivo_de_novedad`). Cada empresa empieza con 8 armados con los textos de Dropi; el
      administrador los edita, ordena y borra, y cada cambio vuelve a clasificar todas las novedades. La auditoría
      guarda los motivos, nunca los textos. Los textos sin motivo que se repiten (dos o más veces: un texto libre con
      un nombre casi nunca se repite) se ven en la página para armar las reglas.

12. **Los momentos** (LOG-02, 31/12/2026): cuándo se confirmó, salió, se entregó y se devolvió cada pedido
    (`momentos`), del historial del pedido completo, con el grupo que la empresa le da a cada estado
    (`Momentos::del_historial`): la primera vez que pasó cada cosa.
    - El historial de estados (`historial_estado`) solo tiene los cambios que vio la sincronización: a un pedido que ya
      estaba entregado cuando se conectó la tienda le falta cuándo salió. **No se reescribe con el del origen**: de él
      salen los cortes y el desempeño del equipo.
    - `v_momentos` da el del origen o, mientras no llega (o si el pedido avanzó después de leerlo), el que vio la
      sincronización.
    - Que un pedido tenga su fila dice que ya se leyó su historial. Si el origen no lo pudo dar, la fila queda vacía y
      no se vuelve a pedir por eso.

## Pruebas

```bash
cargo test -p pedidos                   # grupos sugeridos, líneas, regla del 70 % y casos de uso con dobles
cargo test -p app --test pedidos        # con PostgreSQL: registro, historial, grupos de los estados, retiro,
                                        # búsqueda aislada por empresa, listas por páginas, descargas y
                                        # productos sin catálogo
cargo test -p app --test tiendas        # la tienda de trabajo en todas las pantallas y en el borrado mensual
cargo test -p app --test dinero         # DIN-01 a DIN-07: el costo, la ganancia estimada y la exacta en los reportes
cargo test -p app --test dropi          # con el simulador: el detalle trae la ganancia exacta y el costo del pedido
cargo test -p app --test novedades      # NOV-01 a NOV-05: las novedades de las listas y del historial, los motivos
                                        # y qué pedidos se vuelven a pedir para leer su historial
cargo test -p app --test logistica      # LOG-02: los tiempos salen de los momentos del origen
```
