# Módulo `cortes`

Los cortes de cada empresa (fase 6): a horas programadas, o cuando un administrador lo pide, una foto de los
números de la plataforma (pendientes con su semáforo, lo creado hoy, lo que va en cada grupo, lo entregado y
devuelto hoy, las salidas de pendiente) y, en los de gestión, una fila por persona con lo que hizo desde el corte
anterior y en el día (COR-01 a COR-03, CFG-02). Reemplaza la pestaña **Cortes** del Sheets.

Sigue la plantilla de [`envios`](../envios/README.md): capas, reglas y cómo agregar un caso de uso.

## Qué tiene

| | |
|---|---|
| Esquema | `hora_programada` (las horas de cada tipo), `corte` (la foto de la plataforma, una vez por corte; único por empresa, tipo, día y hora programada) y `corte_persona` (las filas de gestión: persona, «sin marcar» y «equipo»; de todas las tiendas, con `fuente_id` nulo, y desde el 17/12/2026 también de cada tienda) |
| Fachada (`api.rs`) | `tomar_programados` (el trabajo del worker), `sembrar_horas` (las horas de omisión de una empresa nueva, desde `AlCrearEmpresa`) y el puerto `Equipo` (nombres y quiénes confirman), que implementa `crates/app/src/reacciones.rs` con `empresas`. EMP-19: `exportar` (horas, cortes y lo de cada persona en CSV). |
| Casos de uso | `aplicacion/mod.rs` (horas, tomar ahora y el listado) y `aplicacion/toma.rs` (la toma, que comparten el worker y el corte manual) |
| Otros módulos | Lee `pedidos.v_pedido`, `v_historial_estado`, `v_fuente` (las tiendas) y `v_fuente_del_pedido` (la tienda de cada pedido), y `gestion.v_gestion` y `v_atribucion`; la zona, con `configuracion::api::zona_horaria`; la auditoría y los avisos en vivo (tema `cortes`) |
| Worker | `cortes.programados` cada minuto (prioridad 50, clave por minuto): recorre las empresas activas, cada una en su transacción con el alcance de sistema |
| Rutas | `GET /cortes?desde=&hasta=` · `POST /cortes` · `GET /cortes/horas` · `PUT /cortes/horas` |
| Pantalla | `frontend/src/modulos/reportes/Cortes.tsx` (en la página de desempeño): las tablas de los cortes de gestión (gestionados, confirmados y cancelados de cada persona; con una tienda elegida, los de esa tienda, y en los de antes del 17/12/2026 dice que no los tienen), «Tomar corte ahora» y sus horas. Los de la plataforma se siguen tomando y guardando, pero desde el 09/12/2026 no se muestran |

Quién puede qué:

- **`ver_desempeno`**: ve los cortes y las horas (en el sistema anterior, solo el administrador).
- **Administrador**: toma un corte cuando quiere y cambia las horas.

## Reglas propias

1. **Horas de omisión** (las del sistema anterior): gestión a las 08:00, 12:00 y 18:00; plataforma a las 08:00,
   12:00, 18:00 y 23:55. Hasta 12 por tipo, «HH:MM», en orden y sin repetir; una hora mal escrita es un error
   (el sistema anterior la ignoraba). Se cambian con la versión que se leyó (`409` si otra persona las cambió) y
   queda en la auditoría.
2. **Solo la última hora que pasó**: cada minuto, por tipo, se toma la hora programada más reciente que ya pasó
   si no se ha tomado hoy; si el worker estuvo caído, no se recuperan las anteriores (como en el sistema
   anterior). La restricción única hace que nunca se tome dos veces.
3. **Semáforo** de los pendientes por su día de creación: verde (hoy), amarillo (1 día), naranja (2) y rojo (3 o
   más).
4. **Lo del día y lo del corte**: lo del corte es lo registrado después del corte de gestión anterior del mismo
   día (por hora, no por fila de hoja como antes). Gestionados son pedidos distintos con avisos o programados;
   registros, cuántos avisos y programados; confirmados y cancelados, las salidas de pendiente atribuidas.
5. **Filas**: quienes confirman (aunque no hayan hecho nada) y quienes gestionaron o marcaron, por nombre; luego
   «Sin marcar» (si hubo salidas que nadie marcó) y «Equipo».
6. **Entregados y devoluciones del día**: pedidos distintos que entraron hoy a ese grupo según el historial (el
   sistema anterior miraba la última actualización del pedido).
7. **Tomar ahora** toma los dos tipos con la misma foto, sin hora programada y con quién lo pidió.
8. **Listado**: por omisión los últimos 7 días; hasta 120 días antes del último; del más nuevo al más viejo.
9. **La tienda de trabajo** (EMP-22): cada corte de gestión guarda las filas de todas las tiendas y las de cada
   tienda de la empresa (las mismas reglas, con solo sus gestiones y salidas). Con una tienda elegida arriba
   (`X-Notiasis-Tienda`), el listado trae las de esa tienda; los cortes de antes del 17/12/2026 no las tienen y
   salen sin filas. La foto de la plataforma es de toda la empresa (no se muestra).

## Pruebas

```bash
cargo test -p cortes                        # horas, semáforo, filas, qué toca y casos de uso con dobles
cargo test -p app --test cortes             # con PostgreSQL: la foto, las filas, lo del corte, los programados
                                            # una vez y las horas con su versión
cargo test -p app --test matriz_de_acceso   # cada ruta con y sin sesión y que no se vea nada de otra empresa
cargo test -p app --test tiendas            # las filas de cada tienda en un corte tomado a mano
make e2e                                    # e2e/pruebas/tablero.spec.ts (desempeño y cortes)
```
