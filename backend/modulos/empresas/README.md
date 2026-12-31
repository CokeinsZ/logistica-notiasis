# Módulo `empresas`

Empresas (alta solo por la superadministración, inhabilitar, habilitar y cerrar), miembros, roles (Administrador y
Confirmador), permisos, perfiles, invitaciones, las pausas activas de quienes confirman y el selector de empresa. También
resuelve el `ActorDeEmpresa` de cada petición (o que la persona está en una pausa activa). La tienda de trabajo
(EMP-22, la cabecera `X-Notiasis-Tienda`) no pasa por aquí: la lee la capa HTTP de `plataforma` y la agrega al actor;
las tiendas son las fuentes de `pedidos` (`GET /tiendas`).

- **Reglas**: [acceso-y-empresas.md §3 y §4](../../../docs/diseno/acceso-y-empresas.md) y
  [ADR 0012](../../../docs/decisiones/0012-acceso-sesiones-y-actor-de-empresa.md).

## Qué guarda

| Tabla | Qué | Aislamiento |
|---|---|---|
| `empresa` | Empresas: `activa` ⇄ `suspendida` (inhabilitada, con motivo) → `cerrada`. `pendiente` quedó sin uso | RLS: la empresa propia, las de las que es miembro o la plataforma |
| `miembro` | Personas en una empresa: `pendiente`, `activo`, `bloqueado` o `retirado`; rol, propietario y nombre visible | RLS: la empresa o las propias membresías |
| `miembro_permiso` | Permisos individuales | RLS por empresa; cada persona lee los suyos (política `propios`) |
| `perfil` | Plantillas de permisos. Al crear una empresa se siembra Confirmador | RLS por empresa |
| `invitacion` | Personal (un uso, 7 días) o enlace abierto (30 días, uno vigente por empresa). Solo la huella del código | RLS por empresa |
| `pausa` | Pausas activas (EMP-21): de quién, desde y hasta cuándo (de 1 minuto a 4 horas) y quién la programó. Las de una persona no se cruzan (exclusión con `btree_gist`); se borran con el miembro | RLS por empresa; cada persona lee las suyas (política `propias`) |

## Casos de uso

| Casos | Qué |
|---|---|
| EMP-01 · EMP-03 · EMP-04 | Registrar empresas (solo la superadministración), inhabilitarlas con motivo, habilitarlas, cerrarlas y ver su uso. En modo plataforma |
| EMP-05 · EMP-18 | Mis empresas (con permisos efectivos, para el menú) y salir de una |
| EMP-06 · EMP-17 | Editar la empresa y transferir la propiedad |
| EMP-19 | `api::exportar`: la empresa, el equipo, sus permisos, los perfiles, las invitaciones (sin la huella del código) y las pausas activas en CSV. La exportación entera la arma `crates/app/src/exportacion.rs` (solo el propietario; [§3.1](../../../docs/diseno/acceso-y-empresas.md)) |
| EMP-07 · EMP-08 · EMP-09 | Invitaciones personales y enlace abierto (crear, listar, revocar, consultar y aceptar). Aceptar corre en modo plataforma acotado: valida el código y solo toca su empresa |
| EMP-10 a EMP-16 | Equipo: aprobar, bloquear, reactivar, rol, nombre visible, permisos y perfiles |
| EMP-21 | Pausas activas: el administrador las programa (fecha y hora en la zona de la empresa, de `configuracion`; desde el minuto en curso y hasta 90 días después; hasta 50 personas a la vez, solo quienes confirman y están activas), las lista, las cancela o las termina ya. Mientras dura, `resolver_actor` devuelve `AccesoAEmpresa::EnPausa` y la API responde 403 `pausa_activa` en esa empresa; `/yo/empresas` trae la siguiente pausa de cada empresa (para el aviso y la pantalla de pausa). A quien no tiene otra empresa donde trabajar, `fuera_por_pausa` le dice a `app` que le cierre la sesión: 401 `pausa_activa` hasta que termine, también si vuelve a entrar |
| IDN-07 | Enlace de acceso: de activación si la cuenta no tiene contraseña; de restablecimiento solo si no trabaja con otra empresa. Nunca para el propietario ni para un superadministrador (los genera soporte con `notiasis enlace-acceso`) |

**Reglas que se prueban**:

- El propietario no se bloquea, no cambia de rol ni sale.
- Nadie se cambia a sí mismo el rol ni el estado.
- Bloquear a alguien le cierra todas sus sesiones, en la misma transacción; reactivarla no las revive.
- Toda acción queda en la auditoría.
- Los cambios llegan en vivo a las pantallas de la empresa.
- Una pausa activa detiene solo a esa persona, solo en esa empresa y solo mientras dura; no se programa a un
  administrador ni a alguien inactivo, y dos pausas de la misma persona no se cruzan.

## Rutas

| Rutas | Quién |
|---|---|
| `/yo/empresas`, `/registro/*`, `/empresa`, `/miembros/*` | Ver `src/http/` y la [matriz de acceso](../../crates/app/tests/matriz_de_acceso.rs) |
| `/invitaciones/*`, `/perfiles/*` y `/pausas/*` | Administrador |
| `/plataforma/empresas/*` | Superadministrador |

## Pruebas

- **Dominio y casos de uso con dobles**: `cargo test -p empresas`.
- **Pila HTTP**: `crates/app/tests/acceso_y_empresas.rs`, `pausas.rs` y `matriz_de_acceso.rs`.
