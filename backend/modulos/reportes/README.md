# Módulo `reportes`

El tablero de pedidos y el desempeño del equipo (fase 6): cuántos pedidos hay en cada grupo, por día,
transportadora, ciudad y estado, el valor entregado por moneda, los clientes con más de un pedido y los resultados
de quienes confirman, hoy y día por día (REP-01 a REP-05, CLI-03). En la fase 8, los motivos de cancelación por
producto (REP-07), cómo le fue a cada transportadora en cada ciudad (ENV-10) y la efectividad real de cada persona
(REP-06). En la fase 10, las cifras reales con las que se llena la calculadora (CAL-05; la calculadora corre en el
navegador). En la fase 11, el dinero: el valor de cada grupo, los promedios del periodo y lo de «Ahora mismo»
(DIN-04, DIN-05), el valor de los cancelados por motivo (DIN-06) y la rentabilidad por producto (DIN-07). En la fase 12, el
análisis de novedades (NOV-02 a NOV-05). En la fase 13, la logística (LOG-01 a LOG-11). En la fase 14, los costos del mes,
la proyección, la caja y el reporte del periodo (CAJ-01 a CAJ-06). Lee las vistas que publican `pedidos` y `gestion`, y
les suma los totales de los pedidos que ya se borraron. Sus tablas son esos totales y los costos del mes.

Sigue la plantilla de [`envios`](../envios/README.md): capas, reglas y cómo agregar un caso de uso.

## Qué tiene

| | |
|---|---|
| Esquema | `reportes`: `pedidos_borrados`, `productos_borrados`, `resultados_borrados`, `sin_marcar_borrados`, `cancelaciones_borradas`, `cancelaciones_por_producto_borradas`, `efectividad_borrada`, `pedidos_con_novedad_borrados` y `motivos_de_novedad_borrados` (fase 12), `logistica_borrada` (fase 13; desde la fase 14, con el valor), los totales de lo que borró el [borrado mensual](../../../docs/borrado-mensual.md), sin datos personales. Cada total lleva su tienda (`fuente_id`; nulo en lo borrado antes del 17/12/2026); `pedidos_borrados` lleva además la suma de los fletes (`flete`, para la calculadora; nula en lo borrado antes del 18/12/2026) y, desde la fase 11, la de los costos y las ganancias con cuántos los tenían; `productos_borrados`, la moneda y la parte del dinero de cada pedido que se lleva el producto; `cancelaciones_borradas`, la moneda y el valor. Lee también `pedidos.v_dinero` (el costo y la ganancia de cada pedido) y, desde la fase 12, `pedidos.v_novedad` y `v_motivo_novedad`. Lee `pedidos.v_pedido`, `v_linea`, `v_fuente_del_pedido` (la tienda de cada pedido), `gestion.v_gestion`, `v_atribucion` y `v_motivo` (sin datos personales, con la RLS de quien consulta). `costo_del_mes` (fase 14): lo que escribe el administrador, por tienda y mes, con su versión |
| Fachada (`api.rs`) | Los puertos `Equipo` (nombres de las personas y quiénes confirman) y `Tiendas` (las cuentas de Dropi con su moneda), que implementa `crates/app/src/reacciones.rs` con `empresas`, `pedidos` y `dropi`. Para el borrado mensual (`crates/app/src/borrado.rs`): `guardar_totales` de los pedidos que se van a borrar (con su tienda) y `huella`, todo lo que muestran los reportes de la empresa o de una tienda, para comparar antes y después. EMP-19: `exportar` (los totales de lo borrado y los costos del mes en CSV). |
| Casos de uso | `aplicacion/tablero.rs` (ahora mismo, el periodo y las transportadoras por ciudad; sus reglas, en `dominio/rendimiento.rs`), `aplicacion/desempeno.rs` (hoy, día por día, los motivos de cancelación y la efectividad real; sus reglas, en `dominio/cancelaciones.rs` y `dominio/efectividad.rs`), `aplicacion/calculadora.rs` (las cifras reales de la calculadora; sus reglas, en `dominio/calculadora.rs`). El dinero: `dominio/dinero.rs` (las sumas por moneda y grupo) y `dominio/rentabilidad.rs` (DIN-07). `aplicacion/novedades.rs`: el análisis de novedades; sus reglas, en `dominio/novedades.rs`, y su SQL (el mismo para la pantalla y el borrado), en `infraestructura/novedades.rs`. `aplicacion/logistica.rs`: la logística (un nivel, las opciones, el detalle de un producto y el Excel); sus reglas, en `dominio/logistica.rs`, y su SQL, en `infraestructura/logistica.rs`. `aplicacion/costos.rs`: los costos del mes (leerlos y guardarlos); `aplicacion/reporte.rs`: el reporte del periodo, con su libro de Excel en `libro_del_reporte.rs`; sus reglas, en `dominio/costos.rs`, `dominio/proyeccion.rs` y `dominio/caja.rs`. La regla del resultado que gana en cada pedido y día (el desempeño, los motivos y su borrado), en `infraestructura/resultados.rs` |
| Otros módulos | La zona horaria de la empresa, con `configuracion::api::zona_horaria` (`infraestructura/otros_modulos.rs`) |
| Rutas | `GET /tablero/ahora?desde=&hasta=` · `GET /tablero/periodo?desde=&hasta=` · `GET /tablero/transportadoras-por-ciudad?desde=&hasta=` · `GET /desempeno/hoy` · `GET /desempeno?desde=&hasta=` · `GET /desempeno/motivos?desde=&hasta=` · `GET /desempeno/efectividad?desde=&hasta=` · `GET /calculadora/cifras?desde=&hasta=` · `GET /tablero/rentabilidad?desde=&hasta=` · `GET /novedades/analisis?desde=&hasta=&transportadora=&motivo=&sin_motivo=` · `POST /logistica` · `GET /logistica/opciones` · `GET /logistica/producto` · `POST /logistica/exportacion.xlsx` · `GET /costos-del-mes?mes=` · `PUT /costos-del-mes` · `GET /reporte?desde=&hasta=&confirmacion=&devolucion=` · `GET /reporte/exportacion.xlsx` |
| Pantalla | `frontend/src/modulos/reportes/`: el tablero en `/app/tablero`, el desempeño (con los cortes de `cortes`) en `/app/desempeno`, la calculadora en `/app/calculadora` (sus fórmulas, en `calculadora.ts`), el análisis de novedades en `/app/novedades` (`PaginaNovedades.tsx`), la logística en `/app/logistica` (`logistica/`: la página, la tabla en árbol, los filtros, las columnas y el detalle de un producto con su simulador, cuya fórmula está en `simulador.ts`) y el reporte en `/app/reporte` (`reporte/`: la página, los pedidos del periodo, la proyección con la caja y el diálogo de los costos). Los números que se escriben se leen con `numeros.ts` |

Quién puede qué:

- **`ver_pedidos`**: el tablero, con las transportadoras por ciudad, la calculadora con sus cifras reales, el análisis
  de novedades, la logística y el reporte del periodo (su dinero, con `ver_valores`; su Excel, con `exportar`; los
  motivos de cancelación del reporte, con `ver_desempeno`). El dinero
  (el valor entregado, el de cada grupo, los promedios, lo de «Ahora mismo», la rentabilidad por producto y el precio,
  el flete y el costo de la calculadora) sale solo con **`ver_valores`**.
- **Administradores**: los costos del mes.
- **`ver_desempeno`** y **`ver_valores`**: el valor de los cancelados por motivo.
- **`ver_desempeno`**: el desempeño de todo el equipo, con los motivos de cancelación y la efectividad real (en el
  sistema anterior, solo el administrador). Lo propio de cada persona está en Mi día (`gestion`).

## Reglas propias

Son las del sistema anterior (`dropiMetricas_` y `desempeno_`), con las diferencias de
[docs/diseno/paridad-fase-6.md](../../../docs/diseno/paridad-fase-6.md).

1. **Confirmados** = total − pendientes − cancelados (todo lo que avanzó).
2. **Por moneda**: el valor entregado se suma por moneda; nunca se mezclan monedas.
3. **Agrupaciones** (una sola consulta con `GROUPING SETS`):
   - los días, solo los que tienen pedidos, del más viejo al más nuevo;
   - las transportadoras, de más a menos pedidos (sin transportadora: «Sin transportadora»);
   - las 60 ciudades con más pedidos, con su municipio si se reconoció;
   - los estados de más a menos pedidos (los de varios países con el mismo nombre van juntos). Desde el 13/12/2026 el
     tablero no muestra esta tabla (lo pidió el dueño); la API la sigue dando porque la usa la prueba de paridad.
4. **Periodo** del tablero: sin fechas, hoy; una sola fecha, ese día; hasta dos años. Las fechas al revés son un
   error (422).
5. **Duplicados** (CLI-03): por cliente reconocido por su celular, los pedidos de más (Σ pedidos − 1), cuántos
   clientes y cuántos pedidos no tienen celular. La lista trae hasta 150 clientes, el de primer pedido más
   reciente primero, cada uno con sus pedidos del más viejo al más nuevo y sin datos personales.
6. **Resultado que gana** (REP-05): por pedido, día y persona, confirmado gana a cancelado y este a gestionado
   (aviso o programado); a igual resultado, el último. Para el equipo, igual pero sin la persona: un pedido
   trabajado por dos cuenta una vez. Las gestiones anuladas no cuentan.
7. **Franjas**: antes de las 12:00, de 12:00 a 18:00 y desde las 18:00, por la hora del resultado que ganó.
8. **Lo borrado**: cada consulta suma a las vistas las filas de las tablas de `reportes`. Al guardarlas, cada
   pedido queda en una sola fila por agrupación, así que las sumas dan lo mismo que antes de borrar. Hoy no se
   compara con ayer (lo pidió el dueño el 09/12/2026).
9. **Día por día**: por omisión los últimos 7 días; si empieza más de 120 días antes del último, empieza 120
   días antes. Cada día trae lo «sin marcar» (salidas de pendiente que nadie marcó).
10. **Personas**: quienes confirman (activas, con `gestionar_pedidos`, sin ser administradores) y quienes
    tienen resultados en el periodo, por nombre.
11. **Motivos de cancelación** (REP-07, fase 8): los pedidos cuyo resultado del equipo en el día fue cancelado
    (la regla 6), con el motivo de ese cancelado (el último del día); el total es el de los cancelados del equipo
    en el día por día y usa sus mismos días. Por motivo, de más a menos pedidos y «sin motivo» al final; por
    producto, un pedido con dos productos cuenta en los dos (sin los retirados). Un producto se reconoce por su
    ID en Dropi: si cambió de nombre, sale el nombre con más pedidos. La lista trae hasta 200 productos, los de
    más cancelados. Lo borrado guarda el nombre del motivo de ese momento (el motivo puede borrarse después).
12. **Transportadoras por ciudad** (ENV-10, fase 8): de los pedidos creados en el periodo, los que la transportadora
    ya recogió (en camino, en oficina, en novedad, entregados, devueltos o perdidos), por ciudad y transportadora
    como las escribe el origen (igual que las tablas del tablero). **Efectividad** = entregados ÷ terminados
    (entregados, devueltos y perdidos). **Días hasta entregar**: la mediana desde que salió (la primera vez en camino,
    en oficina o en novedad) hasta que se entregó, según `pedidos.v_momentos` (el historial del pedido en Dropi), solo
    de los pedidos que se guardan. Las 60 ciudades con más despachos; en cada una, de más a menos despachos. Los
    conteos suman lo borrado y entran en la huella del borrado; los días no (lo borrado no guarda historial).
13. **Efectividad real** (REP-06, fase 8): de los pedidos que salieron de pendiente como confirmados (la
    atribución de `gestion`, GES-08: lo que de verdad pasó en Dropi, no solo el botón), cómo van hoy, por quien
    marcó la salida; lo que nadie marcó va a «sin marcar» y el equipo suma todo. Cada pedido cuenta una vez: en su
    última salida confirmada (si volvió a pendiente y otra persona lo confirmó, es de esa otra) y en el día de esa
    salida. **Efectividad** = entregados ÷ terminados (entregados, devueltos, perdidos y cancelados después de
    confirmarlos); lo demás va en curso. Sin los retirados. Usa los días del desempeño (la regla 9). Lo borrado
    guarda el día de esa salida, la persona y el grupo en que quedó el pedido.
14. **La tienda de trabajo** (EMP-22): con una tienda elegida arriba (`X-Notiasis-Tienda`, en el
    `ActorDeEmpresa`), cada consulta del tablero y del desempeño cuenta solo sus pedidos: los de `v_pedido` por su
    fuente y las gestiones y atribuciones por la de su pedido (`v_fuente_del_pedido`, que también tiene los
    retirados: las tiendas suman lo mismo que «Todas»). Lo borrado se guarda con su tienda; lo borrado antes del
    17/12/2026 no la tiene y solo cuenta con «Todas las tiendas». El borrado mensual compara la huella de la
    empresa y la de cada tienda.
15. **La calculadora** (CAL-01 a CAL-05, fase 10): sus fórmulas son las de Optimux
    ([docs/analisis-optimux.md §6](../../../docs/analisis-optimux.md#6-calculadora-c1-a-c9)) y corren en el navegador
    (`frontend/src/modulos/reportes/calculadora.ts`). El servidor solo da las cifras reales de los pedidos creados en
    el periodo, en cada moneda (nunca se mezclan): **% de confirmación** = confirmados ÷ decididos (confirmados y
    cancelados: los pendientes todavía no dicen nada); **% de entrega** = entregados ÷ terminados (entregados,
    devueltos y perdidos, la efectividad de ENV-10); **precio** y **flete promedio** de los confirmados, redondeados
    en la unidad menor. Los porcentajes, con un decimal como el tablero. Suman lo borrado; del flete, solo las filas
    que lo guardaron (desde el 18/12/2026). Las cifras por moneda entran en la huella del borrado.
16. **El dinero** (DIN-04 a DIN-07, fase 11), siempre por moneda y en su unidad menor; lo de cada pedido sale de
    `pedidos.v_dinero` (el costo, si todas sus líneas lo tienen; la ganancia exacta que mandó Dropi o, mientras no
    llega, la estimada: total − costo − flete):
    - **Del periodo** (DIN-04): el valor de cada grupo (la suma de los totales) y, de los confirmados, el ticket, el
      flete, el costo y la ganancia promedio, cada uno de los que tienen el dato; y cuántos van con la exacta.
    - **Ahora mismo** (DIN-05): el valor de los pendientes y lo que dejarían; el de lo que sigue en curso (por
      despachar, en camino, en oficina o en novedad), sus fletes (lo que cobraría Dropi si se devuelven) y su ganancia.
    - **Cancelaciones** (DIN-06): el valor de los cancelados de cada motivo (los mismos de la regla 11), sin los
      retirados, que sí cuentan en los motivos.
    - **Rentabilidad por producto** (DIN-07): de los pedidos creados en el periodo que llevaban cada producto, por
      moneda: pedidos, confirmados, entregados, devueltos y en curso; ventas, costo y fletes de los entregados; las
      devoluciones cobradas (los fletes de los devueltos) y la ganancia neta (la de los entregados menos esas
      devoluciones). Un pedido con varios productos reparte su dinero según el costo de cada línea (o sus unidades, si
      a alguna le falta). Se redondea por día, tienda, grupo y producto, el mismo corte que guarda el borrado, así lo
      borrado suma lo mismo. Los 100 de más pedidos; un producto se reconoce por su ID, como en la regla 11.
    - Todo suma lo borrado (lo guardado antes de la fase 11 no tiene dinero: cuenta en los conteos) y entra en la
      huella del borrado mensual.
17. **El análisis de novedades** (NOV-02 a NOV-05, fase 12), de los pedidos creados en el periodo que la transportadora
    ya recogió (los enviados, como ENV-10), en la tienda de trabajo. La unidad es el pedido; las novedades se cuentan
    aparte:
    - **% de novedad** de una transportadora: los que pasaron por novedad ÷ sus enviados.
    - **Por motivo**: un pedido cuenta en cada motivo que tuvo (los motivos no suman el total de su transportadora);
      «otros» (con texto y ninguna regla) y «sin texto» van aparte. El motivo más repetido es el de la empresa con más
      pedidos.
    - **Con solución**: su última novedad (de ese motivo, por motivo) se solucionó en Dropi (`solucionada_en`) o en el
      seguimiento («Solucionado» de GES-18, registrado después de que entró en esa novedad y antes de la siguiente):
      si fue en los dos, cuenta una vez.
    - **Cómo terminó**: por su grupo de hoy, entregado (recuperado), devuelto, perdido o en curso. **Gestionado**: el
      equipo le registró alguna gestión de novedad.
    - Los filtros (una transportadora, un motivo o «sin motivo») no cambian las listas de lo que se puede elegir. Con
      un motivo, los pedidos de cada transportadora son los de ese motivo; los enviados no cambian.
    - Suma lo borrado: el borrado guarda los mismos conteos, por día, tienda, transportadora, grupo, solución y
      gestión, y lo mismo por motivo (con el nombre que tenía), sin textos; entra en la huella.
18. **La logística** (LOG-01 a LOG-11, fase 13), de los pedidos confirmados creados en el periodo (ni pendientes ni
    cancelados: los «confirmados» del tablero), en la tienda y la moneda de trabajo:
    - **El árbol**: cuatro niveles por producto, transportadora, departamento y ciudad, en el orden de la vista (producto
      → transportadora → departamento → ciudad; transportadora → departamento → ciudad → producto; departamento →
      ciudad → transportadora → producto; ciudad → transportadora → producto → departamento). Un pedido va con su
      producto principal (el de más unidades; a igual, el primero), así cada nivel suma lo mismo que sus filas. Se pide
      un nivel a la vez (la ruta: las claves de los de arriba); el total es la suma de las filas.
    - **Las cifras**: confirmados, en curso, entregados, devueltos y perdidos; efectividad (entregados ÷ terminados) y
      entregados ÷ confirmados; % de devolución (devueltos ÷ confirmados); los promedios hasta confirmar, despachar,
      entregar y devolver y los días en curso, ponderados por los que se midieron; con `ver_valores`, el flete promedio,
      con y sin recaudo y la ganancia neta (la de los entregados menos los fletes de los devueltos).
    - **Los tiempos** salen de `pedidos.v_momentos` (31/12/2026): el historial de cada pedido en Dropi o, mientras no se
      lee, los cambios que vio la sincronización. Hasta entregar se mide en los entregados y hasta devolver, en los
      devueltos. La respuesta dice en cuántos se midió cada uno (`medidos_…`); la pantalla lo muestra si son menos del
      90 %.
    - **Comparar** con un mes anterior: el mismo rango de días corrido a ese mes. Si a una tienda de trabajo le faltan
      pedidos del periodo o del comparado (no se trajeron de Dropi: `Tienda::completa_desde`), la respuesta lo dice
      (`incompletas`, `incompletas_antes`), la pantalla avisa y el Excel lo escribe debajo del total. **Filtros**: valores de cada dimensión
      y el rango de una cifra (solo en el primer nivel; el total es el de las filas que quedan).
    - **El Excel**: el árbol completo con las columnas que se ven, en el orden de la tabla, y las del mes comparado.
    - Suma lo borrado (`logistica_borrada`, con los tiempos como suma de segundos y cuántos se midieron) y entra en la
      huella, sin los días en curso (dependen del momento en que se mira).
19. **Los costos, la proyección, la caja y el reporte** (CAJ-01 a CAJ-06, fase 14), de los pedidos creados en el periodo,
    por moneda y en la tienda de trabajo:
    - **Costos del mes**: administrativos y de publicidad de cada tienda, en su moneda y para **todo el mes**. A un
      periodo que no lo cubre entero le toca su parte por días (10 días de septiembre, un tercio). Se avisa de los meses
      en los que a alguna tienda le faltan. Con versión (409 si otra persona los cambió), en la auditoría
      (`costos_del_mes.guardados`) y en vivo (tema `costos`). No se escriben los de un mes que no ha empezado.
    - **Porcentajes**: el de confirmación, de los pendientes; el de devolución, de los confirmados. Si no se escribe uno,
      va el real de cada moneda: confirmados ÷ decididos y devueltos ÷ terminados.
    - **Proyección**: de lo que sigue en curso se devuelve lo que falta para llegar al % esperado de todo lo confirmado
      (entre 0 y todo); de los pendientes se confirma su % y, de esos, se devuelve el suyo. Siempre: en curso +
      confirmaciones = entregas + devoluciones. Utilidad = ganancia de las entregas − fletes de las devoluciones, cada
      flete una sola vez. Con fracciones exactas; se redondea al final.
    - **Caja**: ingreso = ganancia de los entregados; utilidad recibida = ingreso − fletes de los devueltos − costos; la
      proyectada le suma la de la proyección; sobre la inversión = utilidad ÷ costos. Los que no tienen costo del producto
      no suman ganancia, y se dice cuántos son.
    - **Los motivos de cancelación** son los del desempeño (lo que el equipo canceló en esos días, regla 6): no suman lo
      mismo que los pedidos cancelados, que van por el día en que se crearon.
    - **El simulador de un producto** (CAJ-04) corre en el navegador con las medidas de la logística y la misma regla de
      la proyección. % de confirmación = valor confirmado ÷ facturación.
    - **El Excel** sale del mismo `ReporteDelPeriodo` que la pantalla; el PDF es la pantalla impresa.

## Pruebas

```bash
cargo test -p reportes                      # reglas y casos de uso con dobles (sin base)
cargo test -p app --test reportes           # con PostgreSQL: el tablero con dos monedas, duplicados, resultado
                                            # que gana y franjas
cargo test -p app --test motivos            # con PostgreSQL: los motivos de cancelación por producto (REP-07)
cargo test -p app --test transportadoras_por_ciudad   # ENV-10, con el historial de la sincronización
cargo test -p app --test efectividad_real   # REP-06, con las salidas de pendiente que atribuye la sincronización
cargo test -p app --test calculadora        # CAL-05: las cifras por moneda, el dinero con ver_valores, la tienda y el borrado
cargo test -p app --test dinero             # DIN-04 a DIN-07 con un caso hecho a mano, las monedas, la tienda y el borrado
cargo test -p app --test novedades          # NOV-01 a NOV-05 con un caso hecho a mano: transportadora, motivo, solución
cargo test -p app --test logistica          # LOG-01 a LOG-10 con un caso hecho a mano: el árbol, los tiempos, el Excel
cargo test -p app --test reporte            # CAJ-01 a CAJ-06 con un caso hecho a mano: igual al tablero y a la logística,
                                            # los costos con su versión, los permisos, el Excel y el borrado
cargo test -p app --test borrado            # el borrado mensual: los reportes dan lo mismo antes y después
cargo test -p app --test tiendas            # con una tienda, el tablero y el desempeño son solo suyos, también tras borrar
cargo test -p app --test matriz_de_acceso   # cada ruta con y sin sesión y que no se vea nada de otra empresa
make e2e                                    # e2e/pruebas/tablero.spec.ts, paridad.spec.ts, motivos.spec.ts, tiendas.spec.ts y
                                            # calculadora.spec.ts (sus fórmulas con un caso hecho a mano y la pantalla) y
                                            # dinero.spec.ts (el dinero del tablero y la rentabilidad, igual que la API) y
                                            # novedades.spec.ts (el análisis, igual que la API, y los motivos de novedad) y
                                            # logistica.spec.ts (la tabla, igual que la API, sus columnas y el Excel) y
                                            # reporte.spec.ts (el reporte, igual que la API, los costos, lo impreso, el
                                            # Excel y la fórmula del simulador)
```
