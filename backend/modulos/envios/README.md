# Módulo `envios`

Transportadoras, municipios, recomendación de transportadora por ciudad y producto y oficinas (ENV-01 a ENV-07), las
oficinas de la ciudad de un pedido para `gestion` (ENV-08) y los usos de las oficinas con las oficinas propuestas a
partir de las direcciones de los pedidos (ENV-09), la transportadora recomendada para un pedido en la ficha de
`gestion` (ENV-12) y el Excel con las transportadoras y las oficinas (ENV-11).

Es el **módulo de referencia**: todos los módulos siguen su estructura y sus reglas.

## Qué tiene

| | |
|---|---|
| Catálogos por país (sin `empresa_id`) | `transportadora` y `alias_transportadora` (los nombres con que llegan de Dropi); `departamento`, `municipio` (DANE en Colombia) y sus alias. Los mantiene la superadministración ([ADR 0014](../../../docs/decisiones/0014-varios-paises.md)) |
| De cada empresa | `transportadora_de_empresa` (con cuáles transportadoras de los catálogos trabaja la empresa, con una nota para cada una: son las que se eligen en ciudades y oficinas), `recomendacion` (transportadora y alterna por ciudad), `recomendacion_producto` (la transportadora de un producto del catálogo en una ciudad, en vez de la de la ciudad; un producto una vez por ciudad, se borra con la ciudad), `oficina` (dirección para reclamar en oficina, con sus `usos`: en cuántos pedidos guardados se reclama ahí) y `oficina_propuesta` (ENV-09: una dirección de reclamo que se repite en 2 pedidos o más de una ciudad y no es de ninguna oficina; la descartada se guarda descartada mientras algún pedido la tenga). La ciudad se guarda como la escribió la empresa y, si se reconoce, con su municipio |
| Funciones | `envios.resolver_transportadora`, `resolver_departamento` y `resolver_municipio`: de un nombre escrito a su registro, sin tildes ni mayúsculas y con los alias |
| Semilla | Una empresa nueva recibe, si la superadministración lo elige al registrarla (`con_ejemplos`, sí por omisión), las transportadoras de ejemplo en su lista, 53 recomendaciones y 281 oficinas de ejemplo (`semilla/`), en la misma transacción en que se crea |
| Fachada (`api.rs`) | `sembrar_ejemplos` (la empresa nueva) y `oficinas_de_la_ciudad` (ENV-08): las activas de la empresa en el municipio del pedido o, si no se reconoció, por el nombre de la ciudad (y el departamento, si ambos lo tienen); primero las de la transportadora del pedido y luego las más usadas, hasta 20. La usa `gestion` para la ficha y el WhatsApp de oficina. `recomendacion_del_pedido` (ENV-12): la recomendación de la ciudad del pedido (por su municipio o, si no se reconoció, por el nombre) y la de los productos del pedido que van con otra allí, agrupados por transportadora. Y `revisar_oficinas` (ENV-09): cuenta los usos y renueva las propuestas con las direcciones agrupadas que entrega el puerto `DireccionesDePedidos` (lo implementa `crates/app` con la fachada de `pedidos`, que no puede usar este módulo); la llaman el worker cada hora y el borrado mensual de pedidos. EMP-19: `exportar` (lo de la empresa en CSV y los catálogos de transportadoras y municipios, para leer sus ids). |
| Casos de uso | `aplicacion/catalogo.rs` (cualquier sesión), `recomendaciones.rs`, `oficinas.rs` y `propuestas.rs` (la empresa activa), `plataforma.rs` (superadministración). Las reglas de ENV-09 (la frase de reclamo, qué pedido es de qué oficina, qué se propone) están en `dominio/propuesta.rs`; las de la transportadora por producto (un producto una vez por ciudad, hasta 300), en `dominio/recomendacion.rs`. El Excel (ENV-11) lo arma `aplicacion/descarga.rs` con `plataforma::libro` (`rust_xlsxwriter`) |
| Rutas | `GET /envios/transportadoras` · `GET /envios/municipios` · `GET·PUT /envios/mis-transportadoras` · `GET /envios/productos` · `GET·POST /envios/recomendaciones` · `PUT·DELETE /envios/recomendaciones/{id}` · `GET·POST /envios/oficinas` · `PUT /envios/oficinas/{id}` · `GET /envios/oficinas/propuestas` · `POST /envios/oficinas/propuestas/revisar` · `POST /envios/oficinas/propuestas/agregar` · `DELETE /envios/oficinas/propuestas/{id}` · `GET /envios/descarga` · `/plataforma/transportadoras` · `/plataforma/municipios/alias` · `GET /plataforma/municipios/sin-reconocer` |
| Pantalla | `frontend/src/modulos/envios/`, en `/app/envios` y en la superadministración |

Quién puede qué:

- Las recomendaciones y oficinas las ve cualquier miembro.
- Las cambia quien tiene `editar_envios`.
- Las oficinas desactivadas solo las ve quien puede editarlas.
- Las propuestas las ve, revisa, agrega (una por una o hasta 500 a la vez) y descarta quien tiene `editar_envios`. Al
  agregar (o editar) una oficina con la dirección de una propuesta, la oficina se queda con sus pedidos y la
  propuesta se borra.
- Los productos de una ciudad se eligen del catálogo, que se lee con la fachada `productos::api::catalogo` (regla 2):
  los activos de Colombia, y los que la ciudad ya tenía aunque se hayan desactivado.
- El Excel (`GET /envios/descarga`, dos hojas: «Transportadoras» y «Oficinas») lo descarga quien tiene `exportar`
  («Descargar listas»); con `editar_envios` trae también las oficinas desactivadas, con la columna «Activa». Queda en
  la auditoría (`envios.descargados`).

## La plantilla

```text
modulos/envios/
├── Cargo.toml · README.md
├── migraciones/                      # AAAAMMDDhhmmss_envios__descripcion.sql; solo este módulo escribe en `envios`
├── semilla/                          # ejemplos para cada empresa nueva (sin datos personales)
└── src/
    ├── lib.rs                        # publica solo `api`, `ModuloEnvios` y `MIGRACIONES`
    ├── api.rs                        # fachada para otros módulos (p. ej. sembrar_ejemplos)
    ├── modulo.rs                     # construcción: nuevo(pool), rutas(), documentacion()
    ├── dominio/                      # reglas puras; tipos que solo se construyen válidos (DatosOficina, Pais…)
    ├── aplicacion/
    │   ├── mod.rs                    # CasosDeUso<C>: los casos de uso, genéricos en el contexto C
    │   ├── puertos.rs                # traits que implementan PostgreSQL y los dobles
    │   ├── <tema>.rs                 # los casos de uso de un tema (catalogo, recomendaciones…)
    │   ├── errores.rs                # errores con categoría y código estable
    │   └── pruebas.rs                # casos de uso con dobles en memoria (C = ())
    ├── infraestructura/              # adaptadores con SQLx (solo aquí)
    └── http/                         # rutas y OpenAPI; traduce HTTP ⇄ casos de uso
```

Las pruebas con PostgreSQL van en `crates/app/tests/<módulo>.rs`: recorren HTTP → caso de uso → base con el rol
`notiasis_app` y la aplicación completa (incluidas las reacciones entre módulos). Toda ruta nueva se clasifica en
`crates/app/tests/matriz_de_acceso.rs`.

## Reglas

Son un resumen de la §6 del [plan](../../../docs/plan-de-desarrollo.md#6-reglas-de-modularidad).

1. **Dependencias hacia adentro**: `http` → `aplicacion` → `dominio`. `infraestructura` implementa los puertos de
   `aplicacion`. SQLx y Axum no entran en `aplicacion` ni en `dominio`.
2. **Interfaz mínima**: otros módulos usan solo `api.rs`; nadie lee tablas ajenas. Solo `crates/app` conoce a
   todos los módulos. Cuando un módulo debe reaccionar a otro (al crear una empresa, sembrar sus ejemplos),
   el que avisa define un puerto en su `api.rs` y `crates/app` lo implementa (`reacciones.rs`).
3. **Toda transacción tiene alcance** ([ADR 0004](../../../docs/decisiones/0004-contexto-transaccional-con-empresa.md)):
   - `Empresa` para casi todo;
   - `Plataforma` solo en el planificador y la superadministración;
   - `Global` para catálogos compartidos como las transportadoras.
4. **Tablas de una empresa** ([ADR 0005](../../../docs/decisiones/0005-multiempresa-rls.md)):
   - llevan `empresa_id` y llaves compuestas `(empresa_id, …)`;
   - terminan con `CALL nucleo.aislar_por_empresa('esquema.tabla')`;
   - sus consultas filtran por `empresa_id` además de la RLS.
5. **Ediciones concurrentes**: lo que edita más de una persona lleva `version`. El cliente envía la que leyó y,
   si otra persona lo cambió, recibe 409 `registro_cambiado`.
6. **Errores**: cada error de un caso de uso implementa `nucleo::ErrorDeAplicacion`, con una categoría (que define el
   estado HTTP) y un código estable en `snake_case`. `plataforma::http::ErrorHttp` lo convierte en Problem
   Details.
7. **Auditoría y avisos**: cada cambio queda en `auditoria` (`entidad.accion`, con el antes y el después) y avisa
   a las pantallas abiertas de la empresa, en la misma transacción.
8. **La hora** sale de `nucleo::Reloj`, nunca de `Timestamp::now()`. Los logs no llevan datos personales.

## Cómo agregar un caso de uso

1. **Dominio**: tipos y reglas, con pruebas unitarias en el mismo archivo.
2. **Puerto**: un trait en `puertos.rs`, genérico en `C`. Luego el caso de uso en el archivo de su tema,
   como método de `CasosDeUso`.
3. **Pruebas del caso de uso** con dobles en `aplicacion/pruebas.rs`, incluidos los errores.
4. **Adaptador** en `infraestructura/`, con su prueba en `crates/app/tests/` (rol `notiasis_app`, RLS activa).
5. **Ruta y OpenAPI** en `http/`. Después, `make openapi` regenera `openapi.json` y los tipos del frontend.
6. **Pantalla** en `frontend/src/modulos/<modulo>/` y, si el flujo es crítico, su prueba E2E en `e2e/pruebas/`.

## Crear un módulo nuevo

```bash
make modulo NOMBRE=productos DESCRIPCION="Productos de cada empresa y su catálogo."
```

El comando crea la estructura con una migración inicial. Compila y pasa clippy tal como queda. Al final imprime
los pasos para conectarlo en `crates/app`.

## Pruebas

```bash
cargo test -p envios                    # dominio, semilla y casos de uso con dobles
cargo test -p app --test envios         # con PostgreSQL (la base de `make dev` y `.env` cargado)
cargo test -p app --test propuestas_de_oficinas   # ENV-09, con los pedidos
make backend-pruebas                    # todo el backend
```
