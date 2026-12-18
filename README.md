# Logistica Notiasis · plataforma

Plataforma **multiempresa** para confirmar pedidos de Dropi y hacerles seguimiento. Cada empresa tiene sus cuentas
de Dropi (de uno o varios países) y su equipo: administradores y confirmadores. Las empresas las registra la
superadministración, que también las inhabilita si dejan de pagar su mensualidad.

Reemplaza al sistema actual: una página HTML y un Apps Script sobre Google Sheets, documentados a fondo en
[legado/README.md](legado/README.md). Las razones del cambio son la lentitud y los riesgos de seguridad del sistema
actual.

## Estado

| Fase | Qué | Estado |
|---|---|---|
| 0 | Urgencias e investigación de Dropi | Investigación de la API terminada el 01/12/2026 (dos rondas con el token de la empresa) |
| **1** | **Fundaciones**: monorepo, base multiempresa, Compose, CI, frontend, E2E, ADR | **Terminada** (el CI corre en local con `make ci`) |
| **2** | **Plataforma y acceso**: cuentas y sesiones, empresas, equipos e invitaciones, ajustes, auditoría, avisos, cambios en vivo, cola del worker | **Terminada** el 02/12/2026 y ajustada ese día con las decisiones de operación ([plan](docs/plan-de-desarrollo.md)): Dokploy sin Caddy, empresas solo por la superadministración, roles Administrador y Confirmador, política de datos |
| **3** | **Catálogos**: productos con IDs de Dropi, precios por cantidad con vigencia y proveedores; transportadoras y municipios por país; recomendaciones y oficinas por empresa | **Terminada** el 03/12/2026 |
| **4** | **Dropi y pedidos**: cuentas de Dropi por empresa y país con su token cifrado, sincronización en el worker (nunca más de 30 de 50 por minuto), simulador de Dropi, búsqueda y ficha de pedidos, grupo de cada estado, clientes por celular | **Terminada** el 03/12/2026 con el simulador. Falta verla en producción con el token real: historial completo y 7 días de conciliación sin diferencias |
| **5** | **Mi día y gestión**: Mi día con la ruta por color, avisos, programados y marcas; «Por pasar a Dropi» y la atribución de cada salida de pendiente; ficha con línea de tiempo, notas con etiquetas y anticipos con su comprobante; WhatsApp con plantillas; historial del cliente | **Terminada** el 04/12/2026 con el simulador: recorrido completo en el celular y 5 confirmadoras por empresa en 3 empresas a la vez |
| **6** | **Tablero, desempeño y cortes**: tablero con los mismos números del sistema anterior, desempeño por persona, cortes programados con su semáforo y reportes que sobreviven al borrado de los 3 meses | **Terminada** el 05/12/2026 ([paridad](docs/diseno/paridad-fase-6.md)); en preproducción con los pedidos reales desde ese día |
| 7 | Migración, endurecimiento y salida | **En curso**: respaldos con restauración probada y copia externa cifrada ([respaldos](docs/respaldos.md)); importador del Google Sheets con simulacro ([importar-sheets](docs/importar-sheets.md)), que al final no se usa: del Sheets no se trae nada; borrado mensual de los pedidos de más de 3 meses, con simulacro y los reportes intactos ([borrado mensual](docs/borrado-mensual.md)); panel de operación con métricas por empresa, avisos de lo grave y salud para un monitor externo ([despliegue §8](docs/despliegue.md#8-vigilar-la-operación)); revisión OWASP ASVS nivel 1 ([seguridad-asvs](docs/seguridad-asvs.md)); prueba de carga con varias empresas, que cumple las metas ([prueba de carga](docs/prueba-de-carga.md)); plan de marcha en paralelo y día D, guía del equipo y plantilla del contrato de transmisión. Falta la salida con la empresa del dueño ([salida a producción](docs/salida-a-produccion.md)) |
| 8 | **Entrega 2** (*Should*): quién trabaja cada pedido (cartera por cuenta o país, «lo estoy gestionando», reparto y asignación), motivos de cancelación, marcas de clientes y alertas, novedades y pedidos en oficina, usos y propuestas de oficinas, transportadoras por ciudad, efectividad real, exportación de la empresa y la app instalable (PWA) | **Terminada** el 12/12/2026 y entregada el 13/12 en preproducción ([reporte de pruebas](docs/reporte-de-pruebas.md)). Después, a pedido del dueño: plantillas por productos del catálogo, agregar al catálogo los productos sin catálogo, «Agregar todas» las propuestas de oficinas, transportadora por ciudad y producto, la transportadora recomendada en la ficha, Excel de transportadoras y oficinas, pausas activas, la tienda de trabajo (elegir arriba una cuenta de Dropi o todas) y los precios por cantidad (combos) en las plantillas de WhatsApp ([plan](docs/plan-de-desarrollo.md)) |

**Dropi** (01/12/2026): con el token de la empresa del dueño se investigó la API de lectura. Además de lo que ya
hace el Apps Script, permite:

- el historial de estados de cada pedido;
- filtrar por estado y pedir un pedido por ID;
- ver las etiquetas y los movimientos de la transportadora;
- consultar ciudades con fletes y productos con stock.

Esas funciones nuevas entran al plan. Detalle en [integracion-dropi.md](docs/diseno/integracion-dropi.md) y en el
[plan](docs/plan-de-desarrollo.md).

## Partes

| Parte | Tecnología | Dónde |
|---|---|---|
| API y worker | Rust 1.100 · Axum 0.8 · SQLx 0.9 · un binario `notiasis` (`api`, `worker`, `migrar`, `salud`, `openapi`, `crear-superadministrador`, `crear-empresa`, `enlace-acceso`, `importar-sheets`, `borrar-pedidos-viejos`, `exportar-empresa`, `rotar-clave-dropi`, `simulador-dropi`) | [backend/](backend/) |
| Base de datos | PostgreSQL 18; una base para todas las empresas, con seguridad por filas (RLS) | migraciones en cada módulo |
| Frontend | Astro 7 (estático) · React 19 · TanStack Query · tipos generados del OpenAPI | [frontend/](frontend/) |
| Publicación | Dokploy en un VPS: su Traefik pone el dominio y el HTTPS. La API sirve también las páginas del frontend | [docs/despliegue.md](docs/despliegue.md) |
| Pruebas E2E | Playwright, en escritorio y en celular | [e2e/](e2e/) |

## Empezar

Necesita Docker con Compose 2.24 o superior y `make`.

```bash
make dev        # crea .env con claves aleatorias (o le agrega las que falten); construye y levanta todo
```

| Qué | Dónde |
|---|---|
| La app | <http://localhost:8000> |
| Salud de la API | <http://localhost:8000/api/salud/lista> |
| Especificación OpenAPI | <http://localhost:8000/api/v1/openapi.json> |
| Política de datos | <http://localhost:8000/privacidad> |
| PostgreSQL | `127.0.0.1:5432` (usuario `notiasis_propietario`, clave en `.env`) |

**Primeros pasos**. La plataforma no tiene cuentas al empezar; se crean desde la consola, que imprime un enlace
para que cada persona defina su contraseña (vale 72 h):

```bash
docker compose exec api /app/notiasis crear-superadministrador operacion "Operación"
docker compose exec api /app/notiasis crear-empresa "Mi Tienda" dueno "Nombre del dueño"
```

- **Solo un superadministrador registra empresas**, desde **Plataforma** (o con `notiasis crear-empresa`). Ahí mismo las
  inhabilita, con un motivo (por ejemplo, falta de pago), y las vuelve a habilitar.
- El dueño de cada empresa invita a su equipo desde **Equipo**. No hay correo: quien genera un enlace lo copia y
  se lo hace llegar a la persona.
- Contraseñas: mínimo 6 caracteres, con letras, números y un carácter especial.

**Dropi en desarrollo**:

- El worker de `make dev` habla con un **simulador de Dropi**, nunca con Dropi. En **Dropi → Conectar cuenta**
  sirve cualquier token que empiece por `sim-`, como `sim-mi-tienda-0001`.
- Hay tokens para probar casos difíciles: `sim-grande-…`, `sim-vencido-…`, `sim-falla-…` e `sim-inestable-…`
  ([integracion-dropi.md §6](docs/diseno/integracion-dropi.md#6-cómo-probar)).
- No pegue un token real en desarrollo.

**Para desarrollar** fuera de Docker:

- **Rust**: la versión de `backend/rust-toolchain.toml` la instala `rustup` solo.
- **Node 22.23 o superior** (el CI usa 26) y **pnpm 12** (`corepack enable`).
- **Frontend con recarga en vivo**: `cd frontend && pnpm dev`. Abre en <http://localhost:4321/app/> y usa la API
  de `make dev`.

## Comandos

`make` sin argumentos los lista todos.

| Comando | Qué hace |
|---|---|
| `make dev` · `make abajo` · `make logs` | Levantar, detener (conserva los datos) y seguir los logs de la API y del worker |
| `make migrar` | Aplicar migraciones pendientes |
| `make backend-lint` · `make backend-pruebas` | Formato y clippy sin advertencias; pruebas unitarias y de integración con PostgreSQL |
| `make openapi` | Regenerar `openapi.json` y los tipos del frontend después de cambiar rutas |
| `make frontend-check` · `make frontend-build` | Revisar tipos y compilar el frontend |
| `make e2e-instalar` · `make e2e` | Instalar Playwright con Chromium; correr las pruebas de punta a punta contra `make dev` |
| `make esquema-pruebas` · `make verificar-rls` · `make comparar-diseno` | Las 30 pruebas del diseño de la base; que toda tabla con `empresa_id` tenga RLS; que las migraciones coincidan con el diseño |
| `make respaldo` · `make respaldo-pruebas` | Sacar un respaldo ahora; probar respaldo, restauración, `restaurar` y copia externa cifrada ([respaldos](docs/respaldos.md)) |
| `make carga` | Prueba de carga con varias empresas, en un proyecto aparte que se borra al terminar; nunca en producción ([prueba de carga](docs/prueba-de-carga.md)) |
| `make modulo NOMBRE=… DESCRIPCION="…"` | Crear un módulo nuevo con la plantilla |
| `make ci` | Todo lo que corre el CI, en local (con `make dev` arriba) |

## Pruebas

| Nivel | Qué cubre | Cómo |
|---|---|---|
| Unitarias y de casos de uso | Dominio y casos de uso con dobles y reloj ajustable (bloqueo por intentos, vigencia de sesiones, reglas del propietario…) | `make backend-pruebas` |
| Integración | La pila HTTP completa con PostgreSQL real y el rol de la aplicación (RLS activa). Incluye la **matriz de acceso cruzado** sobre todas las rutas, el bloqueo con intentos en paralelo, los cambios en vivo por empresa, la cola del worker, la **sincronización con el simulador** (tres empresas a la vez sin pasar el límite, pausas, token rechazado, conciliación), la gestión (atribución, marcas tardías a la vez, avisos del worker, comprobantes con enlaces firmados), el **importador del Google Sheets** (simulacro sin rastro, cada pestaña a su lugar, repetirlo no duplica nada), el **borrado mensual** (simulacro sin rastro, los reportes dan lo mismo, la sincronización no vuelve a traer lo borrado), la **operación** (respaldos, worker y Dropi por empresa; un aviso por problema y día) y lo de la entrega 2: reparto y toma a la vez, motivos, marcas, seguimiento, propuestas de oficinas, transportadoras por ciudad, efectividad real, exportación de la empresa, pausas activas y la tienda de trabajo (cada pantalla solo con lo suyo; el borrado mensual, igual por tienda) (`backend/crates/app/tests/`) | `make backend-pruebas` (una base temporal por prueba) |
| Esquema | El diseño completo de la base y sus 30 pruebas; las migraciones coinciden con él | `make esquema-pruebas` · `make comparar-diseno` |
| Respaldos | Un respaldo con su manifiesto; restaurarlo en un PostgreSQL vacío con las mismas filas (y detectar uno que no coincide); `restaurar` sin borrar la base anterior; copia externa cifrada y traerla de vuelta; rechazo de una copia sin cifrar; el rol de respaldo no escribe | `make respaldo-pruebas` |
| E2E | Entrar, invitar (personal y enlace abierto), aprobar; la superadministración registra una empresa, la inhabilita y la habilita; conectar una cuenta de Dropi (con el simulador), buscar y abrir un pedido, cambiar el grupo de un estado; el recorrido de una confirmadora en el celular (aviso, WhatsApp, confirmado, «Por pasar a Dropi», Dropi lo refleja, atribución), notas, etiquetas y anticipo con comprobante; el tablero con los números del sistema anterior; reparto, motivos, alertas, novedades y oficina, propuestas de oficinas, transportadoras por ciudad y producto con su Excel, plantillas y productos (con los precios por cantidad en el WhatsApp), pausas activas, la tienda de trabajo (se recuerda al recargar y cabe en el celular), la exportación de la empresa y la PWA; la carga de 5 confirmadoras por empresa en 3 empresas a la vez; accesibilidad (axe) en modo claro y oscuro, 320 px y teclado, también de la política de datos; sin errores de CSP (`e2e/pruebas/`) | `make e2e` |
| Carga | Cuatro empresas con dos años de pedidos y 20 personas trabajando a la vez, mientras una quinta trae su historial de Dropi: el p95 de Mi día, la búsqueda, el tablero de un año y guardar un aviso contra las metas del plan, y que la vecina no frene a las demás | `make carga` ([resultado](docs/prueba-de-carga.md#resultado-del-09122026)) |

El CI ([.github/workflows/ci.yml](.github/workflows/ci.yml)) corre tres trabajos en paralelo:

- **backend**: formato, clippy, pruebas con PostgreSQL, OpenAPI al día y `cargo audit`;
- **frontend**: tipos de la API al día, `astro check`, compilación y que no haya nada en línea;
- **integración**: `make dev`, esquema, RLS, comparación con el diseño, respaldos y E2E.

## Estructura

```text
.
├── backend/            # workspace de Rust
│   ├── crates/         # nucleo · contratos · plataforma · app (binario `notiasis`)
│   ├── modulos/        # un crate por módulo; `envios` es la plantilla
│   └── scripts/        # probar-diseno.sh · verificar-rls.sh · comparar-con-diseno.sh · estructurar-modulo.sh
├── frontend/           # Astro + React: src/pages, src/app, src/modulos, src/compartido
├── e2e/                # Playwright
├── infra/              # Dockerfiles (backend + frontend, respaldos), roles de PostgreSQL, respaldos, prueba de carga, crear-env.sh, renombrar-base-a-notiasis.sh
├── docs/               # plan, diseño de la base, integración con Dropi, decisiones (ADR), operación y guías
├── pruebas/dropi/      # investigación de la API de Dropi (solo lectura; respuestas fuera del repositorio)
└── legado/             # el sistema actual: index.html, google-sheets.txt y su documentación
```

## Documentación

- [Plan de desarrollo](docs/plan-de-desarrollo.md): casos de uso, arquitectura, fases y riesgos.
- [Diseño de la base de datos](docs/diseno/base-de-datos.md) y el [esquema completo](docs/diseno/esquema.sql).
- [Acceso, empresas y equipos](docs/diseno/acceso-y-empresas.md): reglas de sesiones, permisos, invitaciones,
  auditoría y avisos (fase 2).
- [Integración con Dropi](docs/diseno/integracion-dropi.md): lo que se sabe de la API, cómo la usa la plataforma y
  el simulador para probar.
- [Despliegue con Dokploy](docs/despliegue.md), [respaldos](docs/respaldos.md),
  [borrado mensual](docs/borrado-mensual.md), [importar el Google Sheets](docs/importar-sheets.md),
  [revisión OWASP ASVS](docs/seguridad-asvs.md),
  [prueba de carga](docs/prueba-de-carga.md) y
  [política de datos](docs/politica-de-datos.md) (qué promete `/privacidad` y qué le toca a operación).
- Para pasar una tienda a la plataforma: [marcha en paralelo y día D](docs/salida-a-produccion.md),
  [guía del equipo](docs/capacitacion.md) y la plantilla del
  [contrato de transmisión de datos](docs/contrato-de-transmision.md).
- [Decisiones de arquitectura (ADR)](docs/decisiones/README.md).
- [Módulo de referencia `envios`](backend/modulos/envios/README.md): cómo se arma un módulo. Cada módulo tiene su
  README, como [`productos`](backend/modulos/productos/README.md) o [`dropi`](backend/modulos/dropi/README.md).
- [Sistema actual](legado/README.md): casos de uso, flujos, datos e integraciones.

## Seguridad

- **Nunca** suba `.env`, claves ni tokens de Dropi al repositorio, ni los pegue en chats o *issues*.
- En la plataforma, cada empresa escribe sus tokens de Dropi en su pantalla y se guardan cifrados
  ([ADR 0009](docs/decisiones/0009-tokens-dropi-cifrados.md)).
- Las respuestas de Dropi traen datos personales de clientes: se guardan fuera del repositorio y solo se versionan
  anonimizadas.
- La API y el worker usan el rol `notiasis_app`, que no puede saltarse la seguridad por filas. El rol dueño de las tablas
  solo lo usan las migraciones.
