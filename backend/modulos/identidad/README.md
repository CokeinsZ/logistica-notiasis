# Módulo `identidad`

Cuentas globales, sesiones en el servidor, contraseñas, enlaces de activación y restablecimiento, y
superadministradores.

- **Reglas**: [acceso-y-empresas.md §1 y §2](../../../docs/diseno/acceso-y-empresas.md) y
  [ADR 0012](../../../docs/decisiones/0012-acceso-sesiones-y-actor-de-empresa.md).
- **Plantilla**: la de [`envios`](../envios/README.md).

## Qué guarda

| Tabla | Qué | Notas |
|---|---|---|
| `identidad.usuario` | Cuentas | Sin RLS: una cuenta trabaja en varias empresas |
| `identidad.sesion` | Sesiones | Solo la huella (SHA-256) del token de la cookie |
| `identidad.token_usuario` | Enlaces de un solo uso | Solo su huella |

## Casos de uso

| Caso | Qué hace |
|---|---|
| IDN-01 · Iniciar sesión | Argon2id. 5 fallos bloquean la cuenta 15 min, con la fila bloqueada mientras se decide (intentos en paralelo no lo saltan). 20 fallos por IP en 15 min → 429. Una cuenta que no existe da el mismo error y tarda lo mismo |
| IDN-02 · Cerrar sesión | Revoca la sesión en el servidor. `empresas` cierra todas las de una persona al bloquearla (`Cuentas::cerrar_sesiones`) y `app`, la de quien está en una pausa activa (EMP-21) |
| IDN-03 · Mi sesión | Resuelve la cookie en cada petición (lo usa el *middleware* de `app`). 12 h sin uso, 30 días con «Recordarme», nunca más de 30 días |
| IDN-04 · Cambiar mi contraseña | Exige la actual; cierra las demás sesiones |
| IDN-05 · Usar un enlace | Define la contraseña, anula los demás enlaces, cierra todas las sesiones y abre una nueva |
| IDN-08 · Mis sesiones | Listarlas y cerrar otra |
| IDN-09 · Crear superadministradores | `notiasis crear-superadministrador <usuario> "<nombre>"` imprime el enlace de activación |
| Soporte · Enlace de cualquier cuenta | `notiasis enlace-acceso <usuario>` imprime un enlace de activación (sin contraseña) o de restablecimiento: para el propietario, un superadministrador o quien trabaja con varias empresas |
| OPS-04 · Mantenimiento | Borra sesiones y enlaces vencidos o usados hace más de 30 días |

**Contraseña** (02/12/2026): mínimo 6 caracteres, con letras, números y un carácter especial; ni común ni con el
usuario.

**Pendiente**: el segundo factor (IDN-10, entrega 3). IDN-06 (recuperar por correo) se descartó: el administrador
genera el enlace (IDN-07).

## Rutas

| Ruta | Quién |
|---|---|
| `POST·GET·DELETE /auth/sesion` | Pública / sesión |
| `POST /auth/enlace/consulta` · `POST /auth/enlace` | Pública con código, que va en el cuerpo, nunca en la URL |
| `PUT /yo/contrasena` · `GET /yo/sesiones` · `DELETE /yo/sesiones/{id}` | Sesión |

## API para otros módulos

- [`api::Cuentas`](src/api.rs): crear cuentas, buscarlas y generar enlaces dentro de la transacción de quien
  llama. La usa `empresas`.
- `CuentasEnMemoria`: un doble en memoria para las pruebas de esos módulos.
- `ModuloIdentidad::resolver_sesion`: la usa el *middleware* de acceso.

## Pruebas

- **Casos de uso con dobles y reloj ajustable**: `cargo test -p identidad`. Cubren el bloqueo, el límite por
  IP, la vigencia de las sesiones, el cambio de contraseña y los enlaces.
- **Pila HTTP con PostgreSQL**: `crates/app/tests/`, con el bloqueo en paralelo y la revocación de sesiones.
