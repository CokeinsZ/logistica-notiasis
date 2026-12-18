//! Lo que el importador escribe, todo en una transacción de la empresa (`Alcance::Sistema`: la seguridad por filas
//! solo deja tocar sus datos). Cada paso se puede repetir: lo que ya se importó se reconoce por la fila del Sheets
//! (`id_legado`) o por su clave natural, y se cuenta como «ya estaban».
//!
//! Las fechas y horas del Sheets se toman en la zona horaria de la empresa (la del Apps Script era Bogotá).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use auditoria::api::{Auditar, AuditoriaPg, EntradaAuditoria};
use identidad::api::{Cuentas as CuentasDeIdentidad, DatosCuentaNueva, ErrorIdentidad};
use nucleo::IdEmpresa;
use plataforma::base_datos::UnidadDeTrabajo;
use serde_json::{Map, Value, json};
use sqlx::types::Json;

use super::informe::{Informe, Pestana};
use super::legado::{
    self, CambioLegado, ConfigLegada, CorteLegado, EstadoLegado, GestionLegada, NotaLegada, OficinaLegada,
    ProductoLegado, RecomendacionLegada, UsuarioLegado,
};

pub(crate) type Resultado<T> = Result<T, String>;
pub(crate) type Cuentas = dyn CuentasDeIdentidad<UnidadDeTrabajo>;

/// Persona del Sheets (como está escrita en la hoja) → su cuenta en la empresa.
pub(crate) type Personas = HashMap<String, i64>;

const SIN_PEDIDO: &str = "de pedidos que no están en la plataforma";
const SIN_PERSONA: &str = "sin una persona reconocible";

pub(crate) fn bd(error: sqlx::Error) -> String {
    format!("Falló la base de datos: {error}")
}

/// La empresa de destino y la cuenta de Dropi a la que van los pedidos del Sheets.
#[derive(Debug)]
pub(crate) struct Destino {
    pub(crate) empresa: i64,
    pub(crate) fuente: i64,
    pub(crate) pais: String,
    pub(crate) zona: String,
}

/// El nombre de la empresa y su destino. Exige una sola cuenta de Dropi: el Sheets era de una.
pub(crate) async fn destino(c: &mut UnidadDeTrabajo, empresa: i64) -> Resultado<(String, Destino)> {
    let fila: Option<(String, String)> = sqlx::query_as(
        "SELECT e.nombre, coalesce((SELECT a.zona_horaria FROM configuracion.ajustes a WHERE a.empresa_id = e.id), \
                                   'America/Bogota') \
         FROM empresas.empresa e WHERE e.id = $1",
    )
    .bind(empresa)
    .fetch_optional(c.conexion())
    .await
    .map_err(bd)?;
    let Some((nombre, zona)) = fila else {
        return Err(format!("No existe la empresa {empresa}."));
    };
    let fuentes: Vec<(i64, String)> = sqlx::query_as(
        "SELECT id, pais FROM pedidos.fuente WHERE empresa_id = $1 AND origen = 'dropi' ORDER BY id",
    )
    .bind(empresa)
    .fetch_all(c.conexion())
    .await
    .map_err(bd)?;
    let (fuente, pais) = match fuentes.as_slice() {
        [una] => una.clone(),
        [] => {
            return Err(format!(
                "«{nombre}» aún no tiene su cuenta de Dropi: conéctela, espere a que traiga el historial y vuelva a \
                 importar."
            ));
        }
        varias => {
            return Err(format!(
                "«{nombre}» tiene {} cuentas de Dropi y el Sheets era de una sola: no se sabe a cuál van sus pedidos.",
                varias.len()
            ));
        }
    };
    Ok((
        nombre,
        Destino {
            empresa,
            fuente,
            pais,
            zona,
        },
    ))
}

/// Cada texto con su forma normalizada (`nucleo.normalizar`, la de los índices de nombres).
async fn normalizar(c: &mut UnidadDeTrabajo, textos: &[String]) -> Resultado<HashMap<String, String>> {
    if textos.is_empty() {
        return Ok(HashMap::new());
    }
    let filas: Vec<(String, String)> =
        sqlx::query_as("SELECT t, nucleo.normalizar(t) FROM unnest($1::text[]) AS t")
            .bind(textos)
            .fetch_all(c.conexion())
            .await
            .map_err(bd)?;
    Ok(filas.into_iter().collect())
}

/// Sin espacios de más y a lo sumo `maximo` caracteres.
fn nombre_recortado(texto: &str, maximo: usize) -> String {
    let limpio = texto.split_whitespace().collect::<Vec<_>>().join(" ");
    limpio
        .chars()
        .take(maximo)
        .collect::<String>()
        .trim_end()
        .to_owned()
}

fn contar(n: usize) -> i16 {
    i16::try_from(n).unwrap_or(i16::MAX)
}

// ---------------------------------------------------------------------------------------------------------------
// CONFIG
// ---------------------------------------------------------------------------------------------------------------

/// El horario de día de omisión de `configuracion.ajustes`.
const HORARIO_DIA_DE_OMISION: (&str, &str) = ("07:00", "21:00");

/// Etiquetas, horas de los cortes y horario de día del `CONFIG` (las plantillas van después de los productos: ver
/// [`plantillas`]).
pub(crate) async fn configuracion(
    c: &mut UnidadDeTrabajo,
    d: &Destino,
    config: &ConfigLegada,
    informe: &mut Informe,
) -> Resultado<()> {
    etiquetas_del_config(c, d, config, informe).await?;
    for (tipo, nombre, horas) in [
        ("gestion", "gestión", config.cortes_gestion.as_deref()),
        ("plataforma", "plataforma", config.cortes_plataforma.as_deref()),
    ] {
        if let Some(horas) = horas {
            horas_de_cortes(c, d, tipo, nombre, horas, informe).await?;
        }
    }
    if let Some(horario) = config.horario_dia.as_deref() {
        horario_de_dia(c, d, horario, informe).await?;
    }
    Ok(())
}

async fn etiquetas_del_config(
    c: &mut UnidadDeTrabajo,
    d: &Destino,
    config: &ConfigLegada,
    informe: &mut Informe,
) -> Resultado<()> {
    let nombres: Vec<String> = config
        .etiquetas
        .iter()
        .filter_map(|e| legado::recortar(e, 40))
        .collect();
    if nombres.is_empty() {
        return Ok(());
    }
    let orden: Vec<i16> = (0..nombres.len()).map(contar).collect();
    let nuevas: Vec<String> = sqlx::query_scalar(
        "INSERT INTO gestion.etiqueta (empresa_id, nombre, activa, orden) \
         SELECT $1, e.nombre, true, e.orden FROM unnest($2::text[], $3::smallint[]) AS e (nombre, orden) \
         ON CONFLICT DO NOTHING RETURNING nombre",
    )
    .bind(d.empresa)
    .bind(&nombres)
    .bind(&orden)
    .fetch_all(c.conexion())
    .await
    .map_err(bd)?;
    informe.configuracion.push(format!(
        "Etiquetas: {} nuevas, {} ya estaban",
        nuevas.len(),
        nombres.len() - nuevas.len()
    ));
    Ok(())
}

/// Las plantillas del `CONFIG`, con su aviso y si son de anticipo según el nombre (como las elegía el sistema
/// anterior). Van después de los productos: su producto pasa a los del catálogo.
pub(crate) async fn plantillas(
    c: &mut UnidadDeTrabajo,
    d: &Destino,
    config: &ConfigLegada,
    informe: &mut Informe,
) -> Resultado<()> {
    if config.plantillas.is_empty() {
        return Ok(());
    }
    let (mut nombres, mut avisos, mut anticipos, mut productos, mut mensajes, mut orden) = (
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    let mut omitidas: BTreeMap<&str, usize> = BTreeMap::new();
    for p in &config.plantillas {
        let nombre = nombre_recortado(&p.nombre, 60);
        let mensaje = p.mensaje.trim();
        let producto = p.producto.trim();
        let motivo = if nombre.chars().count() < 2 || mensaje.is_empty() {
            Some("sin nombre o sin mensaje")
        } else if mensaje.chars().count() > 1500 {
            Some("con un mensaje de más de 1500 caracteres")
        } else if producto.chars().count() > 80 {
            Some("con un producto de más de 80 caracteres")
        } else {
            None
        };
        if let Some(motivo) = motivo {
            *omitidas.entry(motivo).or_default() += 1;
            continue;
        }
        let (aviso, anticipo) = legado::uso_de_plantilla(&nombre);
        orden.push(contar(nombres.len()));
        nombres.push(nombre);
        avisos.push(aviso);
        anticipos.push(anticipo);
        productos.push((!producto.is_empty()).then(|| producto.to_owned()));
        mensajes.push(mensaje.to_owned());
    }
    // El producto del Sheets (parte del nombre) pasa a los productos del catálogo cuyo nombre lo contiene; si no es de
    // ninguno, la plantilla queda desactivada (sin productos saldría en todos los pedidos).
    let nuevas: Vec<String> = sqlx::query_scalar(
        "WITH entrada AS ( \
           SELECT p.*, ARRAY(SELECT pr.id FROM productos.producto pr \
                             WHERE pr.empresa_id = $1 AND p.producto IS NOT NULL \
                               AND strpos(nucleo.normalizar(pr.nombre), nucleo.normalizar(p.producto)) > 0) AS ids \
           FROM unnest($2::text[], $3::smallint[], $4::boolean[], $5::text[], $6::text[], $7::smallint[]) \
                AS p (nombre, aviso, anticipo, producto, mensaje, orden)), \
         nuevas AS ( \
           INSERT INTO notificaciones.plantilla (empresa_id, nombre, para_aviso, con_anticipo, mensaje, activa, orden) \
           SELECT $1, e.nombre, e.aviso, e.anticipo, e.mensaje, e.producto IS NULL OR cardinality(e.ids) > 0, e.orden \
           FROM entrada e \
           ON CONFLICT DO NOTHING RETURNING id, nombre), \
         sus_productos AS ( \
           INSERT INTO notificaciones.plantilla_producto (empresa_id, plantilla_id, producto_id) \
           SELECT $1, n.id, unnest(e.ids) FROM nuevas n JOIN entrada e ON e.nombre = n.nombre) \
         SELECT nombre FROM nuevas",
    )
    .bind(d.empresa)
    .bind(&nombres)
    .bind(&avisos)
    .bind(&anticipos)
    .bind(&productos)
    .bind(&mensajes)
    .bind(&orden)
    .fetch_all(c.conexion())
    .await
    .map_err(bd)?;
    let mut linea = format!(
        "Plantillas de WhatsApp: {} nuevas, {} ya estaban",
        nuevas.len(),
        nombres.len() - nuevas.len()
    );
    for (motivo, cuantas) in omitidas {
        linea.push_str(&format!(", {cuantas} omitidas {motivo}"));
    }
    informe.configuracion.push(linea);
    Ok(())
}

/// Las horas de los cortes de un tipo pasan a ser las del `CONFIG` (si son otras).
async fn horas_de_cortes(
    c: &mut UnidadDeTrabajo,
    d: &Destino,
    tipo: &str,
    nombre: &str,
    horas: &[String],
    informe: &mut Informe,
) -> Resultado<()> {
    let mut nuevas: Vec<String> = horas.iter().filter_map(|h| legado::hora(h)).collect();
    nuevas.sort();
    nuevas.dedup();
    if nuevas.is_empty() {
        informe.configuracion.push(format!(
            "Horas de los cortes de {nombre}: el CONFIG no trae ninguna válida (se dejan las de la plataforma)"
        ));
        return Ok(());
    }
    let actuales: Vec<String> = sqlx::query_scalar(
        "SELECT to_char(hora, 'HH24:MI') FROM cortes.hora_programada \
         WHERE empresa_id = $1 AND tipo = $2::cortes.tipo AND activa ORDER BY hora",
    )
    .bind(d.empresa)
    .bind(tipo)
    .fetch_all(c.conexion())
    .await
    .map_err(bd)?;
    if actuales == nuevas {
        informe.configuracion.push(format!(
            "Horas de los cortes de {nombre}: ya eran {}",
            nuevas.join(", ")
        ));
        return Ok(());
    }
    sqlx::query("DELETE FROM cortes.hora_programada WHERE empresa_id = $1 AND tipo = $2::cortes.tipo")
        .bind(d.empresa)
        .bind(tipo)
        .execute(c.conexion())
        .await
        .map_err(bd)?;
    sqlx::query(
        "INSERT INTO cortes.hora_programada (empresa_id, tipo, hora) \
         SELECT $1, $2::cortes.tipo, h::time FROM unnest($3::text[]) AS h",
    )
    .bind(d.empresa)
    .bind(tipo)
    .bind(&nuevas)
    .execute(c.conexion())
    .await
    .map_err(bd)?;
    let antes = if actuales.is_empty() {
        "ninguna".to_owned()
    } else {
        actuales.join(", ")
    };
    informe.configuracion.push(format!(
        "Horas de los cortes de {nombre}: {} (antes: {antes})",
        nuevas.join(", ")
    ));
    Ok(())
}

async fn horario_de_dia(
    c: &mut UnidadDeTrabajo,
    d: &Destino,
    horario: &[String],
    informe: &mut Informe,
) -> Resultado<()> {
    let horas: Vec<String> = horario.iter().filter_map(|h| legado::hora(h)).collect();
    let [inicio, fin] = horas.as_slice() else {
        informe
            .configuracion
            .push("Horario de día: el CONFIG no trae inicio y fin (se deja el de la plataforma)".into());
        return Ok(());
    };
    if inicio >= fin {
        informe.configuracion.push(format!(
            "Horario de día: {inicio} a {fin} no es válido (se deja el de la plataforma)"
        ));
        return Ok(());
    }
    let actual: Option<(String, String)> = sqlx::query_as(
        "SELECT to_char(horario_dia_inicio, 'HH24:MI'), to_char(horario_dia_fin, 'HH24:MI') \
         FROM configuracion.ajustes WHERE empresa_id = $1",
    )
    .bind(d.empresa)
    .fetch_optional(c.conexion())
    .await
    .map_err(bd)?;
    let (antes_inicio, antes_fin) = actual.unwrap_or_else(|| {
        (
            HORARIO_DIA_DE_OMISION.0.to_owned(),
            HORARIO_DIA_DE_OMISION.1.to_owned(),
        )
    });
    if (&antes_inicio, &antes_fin) == (inicio, fin) {
        informe
            .configuracion
            .push(format!("Horario de día: ya era de {inicio} a {fin}"));
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO configuracion.ajustes AS a (empresa_id, horario_dia_inicio, horario_dia_fin) \
         VALUES ($1, $2::time, $3::time) \
         ON CONFLICT (empresa_id) DO UPDATE SET horario_dia_inicio = EXCLUDED.horario_dia_inicio, \
                horario_dia_fin = EXCLUDED.horario_dia_fin, version = a.version + 1",
    )
    .bind(d.empresa)
    .bind(inicio)
    .bind(fin)
    .execute(c.conexion())
    .await
    .map_err(bd)?;
    informe.configuracion.push(format!(
        "Horario de día: de {inicio} a {fin} (antes: de {antes_inicio} a {antes_fin})"
    ));
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// Usuarios y personas
// ---------------------------------------------------------------------------------------------------------------

async fn miembro_con_nombre(c: &mut UnidadDeTrabajo, d: &Destino, nombre: &str) -> Resultado<Option<i64>> {
    sqlx::query_scalar(
        "SELECT usuario_id FROM empresas.miembro \
         WHERE empresa_id = $1 AND nucleo.normalizar(nombre_visible) = nucleo.normalizar($2)",
    )
    .bind(d.empresa)
    .bind(nombre)
    .fetch_optional(c.conexion())
    .await
    .map_err(bd)
}

async fn agregar_miembro(
    c: &mut UnidadDeTrabajo,
    d: &Destino,
    usuario: i64,
    nombre_visible: &str,
    rol: &str,
    estado: &str,
) -> Resultado<()> {
    sqlx::query(
        "INSERT INTO empresas.miembro (empresa_id, usuario_id, nombre_visible, rol, estado) \
         VALUES ($1, $2, $3, $4::empresas.rol, $5::empresas.estado_miembro)",
    )
    .bind(d.empresa)
    .bind(usuario)
    .bind(nombre_visible)
    .bind(rol)
    .bind(estado)
    .execute(c.conexion())
    .await
    .map_err(bd)?;
    Ok(())
}

/// Cada fila de Usuarios: la cuenta (sin contraseña: entra con su enlace de activación) y su membresía con el
/// rol, el estado y los permisos del Sheets. Quien ya es miembro no se toca. Devuelve el nombre de cada persona en
/// el Sheets (normalizado) → su cuenta, para reconocerla en el historial aunque en la plataforma se llame distinto.
pub(crate) async fn usuarios(
    c: &mut UnidadDeTrabajo,
    cuentas: &Cuentas,
    d: &Destino,
    usuarios: &[UsuarioLegado],
    informe: &mut Informe,
) -> Resultado<HashMap<String, i64>> {
    let nombres: Vec<String> = usuarios.iter().map(|u| u.nombre.clone()).collect();
    let normalizados = normalizar(c, &nombres).await?;
    let mut alias = HashMap::new();
    for u in usuarios {
        let clave = normalizados.get(&u.nombre).cloned().unwrap_or_default();
        let cuenta = cuentas
            .buscar_por_usuario(c, &u.login)
            .await
            .map_err(|e| format!("No se pudo buscar la cuenta «{}»: {e}", u.login))?;
        if let Some(cuenta) = &cuenta {
            let es_miembro: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM empresas.miembro WHERE empresa_id = $1 AND usuario_id = $2)",
            )
            .bind(d.empresa)
            .bind(cuenta.id.valor())
            .fetch_one(c.conexion())
            .await
            .map_err(bd)?;
            if es_miembro {
                informe.conteo(Pestana::Usuarios).ya_estaban += 1;
                alias.insert(clave, cuenta.id.valor());
                continue;
            }
        }
        let visible = nombre_recortado(&u.nombre, 60);
        if let Some(otro) = miembro_con_nombre(c, d, &visible).await? {
            informe.omitida(
                Pestana::Usuarios,
                "con el nombre de alguien que ya está en el equipo (se toman como la misma persona)",
            );
            alias.insert(clave, otro);
            continue;
        }
        let id = match cuenta {
            Some(cuenta) => cuenta.id.valor(),
            None => {
                let datos = DatosCuentaNueva {
                    usuario: u.login.clone(),
                    nombre: nombre_recortado(&u.nombre, 80),
                    contrasena: None,
                };
                match cuentas.crear(c, datos).await {
                    Ok(id) => {
                        informe.cuentas_nuevas.push(u.login.clone());
                        id.valor()
                    }
                    Err(ErrorIdentidad::Datos(_)) => {
                        informe.omitida(Pestana::Usuarios, "con un usuario que la plataforma no admite");
                        continue;
                    }
                    Err(e) => return Err(format!("No se pudo crear la cuenta «{}»: {e}", u.login)),
                }
            }
        };
        agregar_miembro(c, d, id, &visible, u.rol, u.estado).await?;
        // Los administradores tienen todos los permisos por su rol.
        if u.rol == "confirmador" && !u.permisos.is_empty() {
            sqlx::query(
                "INSERT INTO empresas.miembro_permiso (empresa_id, usuario_id, permiso) \
                 SELECT $1, $2, p::empresas.permiso FROM unnest($3::text[]) AS p ON CONFLICT DO NOTHING",
            )
            .bind(d.empresa)
            .bind(id)
            .bind(&u.permisos)
            .execute(c.conexion())
            .await
            .map_err(bd)?;
        }
        informe.conteo(Pestana::Usuarios).importadas += 1;
        alias.insert(clave, id);
    }
    Ok(alias)
}

/// Cada persona del historial → su cuenta: por su nombre en Usuarios o por el nombre visible de un miembro. Quien
/// no está en ninguno (ya no trabaja allí) queda como miembro retirado con una cuenta sin contraseña, para que su
/// historial conserve su nombre. Los nombres de menos de 2 caracteres no se reconocen.
pub(crate) async fn personas(
    c: &mut UnidadDeTrabajo,
    cuentas: &Cuentas,
    d: &Destino,
    nombres: &BTreeSet<String>,
    alias: &HashMap<String, i64>,
    informe: &mut Informe,
) -> Resultado<Personas> {
    let lista: Vec<String> = nombres.iter().cloned().collect();
    let normalizados = normalizar(c, &lista).await?;
    let miembros: Vec<(String, i64)> = sqlx::query_as(
        "SELECT nucleo.normalizar(nombre_visible), usuario_id FROM empresas.miembro WHERE empresa_id = $1",
    )
    .bind(d.empresa)
    .fetch_all(c.conexion())
    .await
    .map_err(bd)?;
    let mut conocidos: HashMap<String, i64> = miembros.into_iter().collect();
    // Los alias (nombre en el Sheets) ganan: la persona pudo cambiar su nombre visible en la plataforma.
    conocidos.extend(alias.iter().map(|(k, v)| (k.clone(), *v)));
    let mut personas = Personas::new();
    let mut siguiente = 1_u32;
    for persona in nombres {
        let clave = normalizados.get(persona).cloned().unwrap_or_default();
        if let Some(id) = conocidos.get(&clave) {
            personas.insert(persona.clone(), *id);
            continue;
        }
        let visible = nombre_recortado(persona, 60);
        if visible.chars().count() < 2 {
            continue;
        }
        if let Some(id) = miembro_con_nombre(c, d, &visible).await? {
            conocidos.insert(clave, id);
            personas.insert(persona.clone(), id);
            continue;
        }
        let usuario = loop {
            let candidato = format!("legado.{}.{siguiente}", d.empresa);
            siguiente += 1;
            let existe = cuentas
                .buscar_por_usuario(c, &candidato)
                .await
                .map_err(|e| format!("No se pudo buscar la cuenta «{candidato}»: {e}"))?;
            if existe.is_none() {
                break candidato;
            }
        };
        let datos = DatosCuentaNueva {
            usuario,
            nombre: nombre_recortado(persona, 80),
            contrasena: None,
        };
        let id = cuentas
            .crear(c, datos)
            .await
            .map_err(|e| format!("No se pudo crear la cuenta de «{visible}»: {e}"))?
            .valor();
        agregar_miembro(c, d, id, &visible, "confirmador", "retirado").await?;
        informe.personas_sin_cuenta.push(visible);
        conocidos.insert(clave, id);
        personas.insert(persona.clone(), id);
    }
    Ok(personas)
}

// ---------------------------------------------------------------------------------------------------------------
// Estados y pedidos
// ---------------------------------------------------------------------------------------------------------------

/// Los estados de Dropi con su grupo. Si en el Sheets alguien le cambió el grupo a un estado (Grupo distinto del
/// sugerido), esa decisión pasa a la plataforma, salvo que allí ya hayan elegido otro. Los que la plataforma aún no
/// ha visto se crean.
pub(crate) async fn estados(
    c: &mut UnidadDeTrabajo,
    d: &Destino,
    estados: &[EstadoLegado],
    informe: &mut Informe,
) -> Resultado<()> {
    if estados.is_empty() {
        return Ok(());
    }
    let nombres: Vec<String> = estados.iter().map(|e| e.nombre.clone()).collect();
    let normalizados = normalizar(c, &nombres).await?;
    let filas: Vec<(String, i64, String, Option<String>)> = sqlx::query_as(
        "SELECT nucleo.normalizar(nombre), id, grupo_sugerido::text, grupo_asignado::text \
         FROM pedidos.estado_externo WHERE empresa_id = $1 AND origen = 'dropi' AND pais = $2",
    )
    .bind(d.empresa)
    .bind(&d.pais)
    .fetch_all(c.conexion())
    .await
    .map_err(bd)?;
    let actuales: HashMap<String, (i64, String, Option<String>)> = filas
        .into_iter()
        .map(|(clave, id, sugerido, asignado)| (clave, (id, sugerido, asignado)))
        .collect();
    let mut vistos = HashSet::new();
    let (mut con_grupo_del_sheets, mut diferencias) = (0, Vec::new());
    for e in estados {
        let clave = normalizados.get(&e.nombre).cloned().unwrap_or_default();
        if !vistos.insert(clave.clone()) {
            informe.omitida(Pestana::Estados, "repetidos en la hoja");
            continue;
        }
        let decidido = (e.grupo != e.sugerido).then_some(e.grupo);
        let Some((id, sugerido, asignado)) = actuales.get(&clave) else {
            sqlx::query(
                "INSERT INTO pedidos.estado_externo (empresa_id, pais, nombre, grupo_sugerido, grupo_asignado) \
                 VALUES ($1, $2, $3, $4::pedidos.grupo_estado, $5::pedidos.grupo_estado)",
            )
            .bind(d.empresa)
            .bind(&d.pais)
            .bind(&e.nombre)
            .bind(e.sugerido)
            .bind(decidido)
            .execute(c.conexion())
            .await
            .map_err(bd)?;
            informe.conteo(Pestana::Estados).importadas += 1;
            continue;
        };
        let grupo_actual = asignado.as_deref().unwrap_or(sugerido);
        match (decidido, asignado.as_deref()) {
            (Some(grupo), None) if grupo != sugerido => {
                // El disparador `estado_propagar_grupo` pasa sus pedidos al grupo nuevo.
                sqlx::query(
                    "UPDATE pedidos.estado_externo SET grupo_asignado = $3::pedidos.grupo_estado, version = version + 1 \
                     WHERE empresa_id = $1 AND id = $2",
                )
                .bind(d.empresa)
                .bind(id)
                .bind(grupo)
                .execute(c.conexion())
                .await
                .map_err(bd)?;
                con_grupo_del_sheets += 1;
                informe.conteo(Pestana::Estados).importadas += 1;
            }
            (Some(grupo), Some(elegido)) if grupo != elegido => {
                informe.omitida(
                    Pestana::Estados,
                    "con otro grupo ya elegido en la plataforma (se deja ese)",
                );
                diferencias.push(format!(
                    "«{}»: {grupo} en el Sheets, {elegido} en la plataforma",
                    e.nombre
                ));
            }
            _ => {
                if e.grupo != grupo_actual {
                    diferencias.push(format!(
                        "«{}»: {} en el Sheets, {grupo_actual} en la plataforma",
                        e.nombre, e.grupo
                    ));
                }
                informe.conteo(Pestana::Estados).ya_estaban += 1;
            }
        }
    }
    if con_grupo_del_sheets > 0 {
        informe.nota(
            Pestana::Estados,
            format!(
                "{con_grupo_del_sheets} pasan al grupo que se les dio en el Sheets (y sus pedidos con ellos)"
            ),
        );
    }
    if !diferencias.is_empty() {
        let total = diferencias.len();
        let mut nota = format!(
            "Con otro grupo en la plataforma (revíselos en Estados): {}",
            diferencias
                .iter()
                .take(10)
                .cloned()
                .collect::<Vec<_>>()
                .join("; ")
        );
        if total > 10 {
            nota.push_str(&format!("; y {} más", total - 10));
        }
        informe.nota(Pestana::Estados, nota);
    }
    Ok(())
}

/// Número de Dropi → pedido de la plataforma (de la cuenta de Dropi de la empresa).
pub(crate) async fn pedidos(
    c: &mut UnidadDeTrabajo,
    d: &Destino,
    numeros: &[i64],
) -> Resultado<HashMap<i64, i64>> {
    if numeros.is_empty() {
        return Ok(HashMap::new());
    }
    let filas: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT id_externo, id FROM pedidos.pedido \
         WHERE empresa_id = $1 AND fuente_id = $2 AND id_externo = ANY($3::bigint[])",
    )
    .bind(d.empresa)
    .bind(d.fuente)
    .bind(numeros)
    .fetch_all(c.conexion())
    .await
    .map_err(bd)?;
    Ok(filas.into_iter().collect())
}

// ---------------------------------------------------------------------------------------------------------------
// Gestiones y notas
// ---------------------------------------------------------------------------------------------------------------

pub(crate) async fn gestiones(
    c: &mut UnidadDeTrabajo,
    d: &Destino,
    gestiones: &[GestionLegada],
    pedidos: &HashMap<i64, i64>,
    personas: &Personas,
    informe: &mut Informe,
) -> Resultado<()> {
    let mut filas: Vec<(&GestionLegada, i64, i64)> = Vec::new();
    for g in gestiones {
        let Some(&pedido) = pedidos.get(&g.pedido) else {
            informe.omitida(Pestana::Gestiones, SIN_PEDIDO);
            continue;
        };
        let Some(&usuario) = personas.get(&g.persona) else {
            informe.omitida(Pestana::Gestiones, SIN_PERSONA);
            continue;
        };
        filas.push((g, pedido, usuario));
    }
    if filas.is_empty() {
        return Ok(());
    }
    // En orden: la plataforma toma la última marca de cada pedido.
    filas.sort_by(|a, b| (&a.0.fecha, &a.0.hora).cmp(&(&b.0.fecha, &b.0.hora)));
    let pedido: Vec<i64> = filas.iter().map(|f| f.1).collect();
    let usuario: Vec<i64> = filas.iter().map(|f| f.2).collect();
    let resultado: Vec<&str> = filas.iter().map(|f| f.0.resultado).collect();
    let fecha: Vec<&str> = filas.iter().map(|f| f.0.fecha.as_str()).collect();
    let hora: Vec<&str> = filas.iter().map(|f| f.0.hora.as_str()).collect();
    let programada: Vec<Option<&str>> = filas.iter().map(|f| f.0.programada.as_deref()).collect();
    let anticipo: Vec<bool> = filas.iter().map(|f| f.0.anticipo).collect();
    let nota: Vec<Option<&str>> = filas.iter().map(|f| f.0.nota.as_deref()).collect();
    let clave: Vec<&str> = filas.iter().map(|f| f.0.clave.as_str()).collect();
    let insertadas = sqlx::query(
        "INSERT INTO gestion.gestion (empresa_id, pedido_id, resultado, usuario_id, registrada_en, fecha_operacion, \
                hora_operacion, programada_para, esperando_anticipo, nota, id_legado) \
         SELECT $1, g.pedido, g.resultado::gestion.resultado, g.usuario, (g.fecha || ' ' || g.hora)::timestamp AT TIME ZONE $2, \
                g.fecha::date, g.hora::time, g.programada::date, g.anticipo, g.nota, g.clave \
         FROM unnest($3::bigint[], $4::text[], $5::bigint[], $6::text[], $7::text[], $8::text[], $9::boolean[], \
                     $10::text[], $11::text[]) \
              AS g (pedido, resultado, usuario, fecha, hora, programada, anticipo, nota, clave) \
         ON CONFLICT (empresa_id, id_legado) WHERE id_legado IS NOT NULL DO NOTHING",
    )
    .bind(d.empresa)
    .bind(&d.zona)
    .bind(&pedido)
    .bind(&resultado)
    .bind(&usuario)
    .bind(&fecha)
    .bind(&hora)
    .bind(&programada)
    .bind(&anticipo)
    .bind(&nota)
    .bind(&clave)
    .execute(c.conexion())
    .await
    .map_err(bd)?
    .rows_affected();
    let insertadas = usize::try_from(insertadas).unwrap_or(usize::MAX);
    let cuentas = informe.conteo(Pestana::Gestiones);
    cuentas.importadas += insertadas;
    cuentas.ya_estaban += filas.len().saturating_sub(insertadas);
    Ok(())
}

/// Las notas de la bitácora con sus etiquetas y el estado que tenía el pedido. Las etiquetas que ya no están en la
/// configuración se crean inactivas: siguen en las notas viejas, no en los botones.
pub(crate) async fn notas(
    c: &mut UnidadDeTrabajo,
    d: &Destino,
    notas: &[NotaLegada],
    pedidos: &HashMap<i64, i64>,
    personas: &Personas,
    informe: &mut Informe,
) -> Resultado<()> {
    let mut filas: Vec<(&NotaLegada, i64, i64)> = Vec::new();
    for n in notas {
        let Some(&pedido) = pedidos.get(&n.pedido) else {
            informe.omitida(Pestana::Bitacora, SIN_PEDIDO);
            continue;
        };
        let Some(&usuario) = personas.get(&n.persona) else {
            informe.omitida(Pestana::Bitacora, SIN_PERSONA);
            continue;
        };
        filas.push((n, pedido, usuario));
    }
    if filas.is_empty() {
        return Ok(());
    }
    filas.sort_by(|a, b| (&a.0.fecha, &a.0.hora).cmp(&(&b.0.fecha, &b.0.hora)));
    let pedido: Vec<i64> = filas.iter().map(|f| f.1).collect();
    let usuario: Vec<i64> = filas.iter().map(|f| f.2).collect();
    let texto: Vec<Option<&str>> = filas.iter().map(|f| f.0.texto.as_deref()).collect();
    let estado: Vec<Option<&str>> = filas.iter().map(|f| f.0.estado.as_deref()).collect();
    let fecha: Vec<&str> = filas.iter().map(|f| f.0.fecha.as_str()).collect();
    let hora: Vec<&str> = filas.iter().map(|f| f.0.hora.as_str()).collect();
    let clave: Vec<&str> = filas.iter().map(|f| f.0.clave.as_str()).collect();
    let nuevas: Vec<(i64, String)> = sqlx::query_as(
        "INSERT INTO gestion.nota (empresa_id, pedido_id, usuario_id, texto, estado_externo_id, creada_en, id_legado) \
         SELECT $1, n.pedido, n.usuario, n.texto, \
                (SELECT e.id FROM pedidos.estado_externo e \
                 WHERE e.empresa_id = $1 AND e.origen = 'dropi' AND e.pais = $3 \
                   AND nucleo.normalizar(e.nombre) = nucleo.normalizar(n.estado)), \
                (n.fecha || ' ' || n.hora)::timestamp AT TIME ZONE $2, n.clave \
         FROM unnest($4::bigint[], $5::bigint[], $6::text[], $7::text[], $8::text[], $9::text[], $10::text[]) \
              AS n (pedido, usuario, texto, estado, fecha, hora, clave) \
         ON CONFLICT (empresa_id, id_legado) WHERE id_legado IS NOT NULL DO NOTHING \
         RETURNING id, id_legado",
    )
    .bind(d.empresa)
    .bind(&d.zona)
    .bind(&d.pais)
    .bind(&pedido)
    .bind(&usuario)
    .bind(&texto)
    .bind(&estado)
    .bind(&fecha)
    .bind(&hora)
    .bind(&clave)
    .fetch_all(c.conexion())
    .await
    .map_err(bd)?;
    let cuentas = informe.conteo(Pestana::Bitacora);
    cuentas.importadas += nuevas.len();
    cuentas.ya_estaban += filas.len().saturating_sub(nuevas.len());

    let por_clave: HashMap<&str, &NotaLegada> = filas.iter().map(|f| (f.0.clave.as_str(), f.0)).collect();
    let (mut ids, mut etiquetas): (Vec<i64>, Vec<&str>) = (Vec::new(), Vec::new());
    for (id, clave) in &nuevas {
        for etiqueta in por_clave
            .get(clave.as_str())
            .map(|n| n.etiquetas.as_slice())
            .unwrap_or_default()
        {
            ids.push(*id);
            etiquetas.push(etiqueta);
        }
    }
    if etiquetas.is_empty() {
        return Ok(());
    }
    let inactivas: Vec<String> = sqlx::query_scalar(
        "INSERT INTO gestion.etiqueta (empresa_id, nombre, activa, orden) \
         SELECT $1, t, false, 0 FROM unnest($2::text[]) AS t \
         WHERE NOT EXISTS (SELECT 1 FROM gestion.etiqueta e \
                           WHERE e.empresa_id = $1 AND nucleo.normalizar(e.nombre) = nucleo.normalizar(t)) \
         ON CONFLICT DO NOTHING RETURNING nombre",
    )
    .bind(d.empresa)
    .bind(&etiquetas)
    .fetch_all(c.conexion())
    .await
    .map_err(bd)?;
    if !inactivas.is_empty() {
        informe.nota(
            Pestana::Bitacora,
            format!(
                "{} etiquetas que ya no estaban en la configuración quedan inactivas: {}",
                inactivas.len(),
                inactivas.join(", ")
            ),
        );
    }
    sqlx::query(
        "INSERT INTO gestion.nota_etiqueta (empresa_id, nota_id, etiqueta_id) \
         SELECT $1, x.nota, e.id FROM unnest($2::bigint[], $3::text[]) AS x (nota, etiqueta) \
         JOIN gestion.etiqueta e ON e.empresa_id = $1 AND nucleo.normalizar(e.nombre) = nucleo.normalizar(x.etiqueta) \
         ON CONFLICT DO NOTHING",
    )
    .bind(d.empresa)
    .bind(&ids)
    .bind(&etiquetas)
    .execute(c.conexion())
    .await
    .map_err(bd)?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// Cambios: salidas de pendiente y su atribución
// ---------------------------------------------------------------------------------------------------------------

/// Un cambio del Sheets frente a la plataforma.
#[derive(Debug, sqlx::FromRow)]
struct Emparejado {
    /// La posición del cambio en las filas.
    i: i32,
    /// El estado nuevo en la plataforma y su grupo (`None` si no lo conoce).
    estado: Option<i64>,
    grupo: Option<String>,
    /// La salida de pendiente del historial que le corresponde, si la hay.
    historial: Option<i64>,
}

impl Emparejado {
    fn indice(&self) -> usize {
        usize::try_from(self.i).unwrap_or(usize::MAX)
    }
}

/// Para cada cambio: su estado en la plataforma (id y grupo) y la salida de pendiente del historial que le
/// corresponde (la del mismo pedido, cancelada o no como él, más cercana en el tiempo y a menos de un día).
async fn emparejar(
    c: &mut UnidadDeTrabajo,
    d: &Destino,
    filas: &[(&CambioLegado, i64, Option<i64>)],
    indices: &[usize],
) -> Resultado<Vec<Emparejado>> {
    let i: Vec<i32> = indices
        .iter()
        .map(|i| i32::try_from(*i).unwrap_or(i32::MAX))
        .collect();
    let pedido: Vec<i64> = indices.iter().map(|i| filas[*i].1).collect();
    let estado: Vec<&str> = indices.iter().map(|i| filas[*i].0.estado.as_str()).collect();
    let fecha: Vec<&str> = indices.iter().map(|i| filas[*i].0.fecha.as_str()).collect();
    let hora: Vec<&str> = indices.iter().map(|i| filas[*i].0.hora.as_str()).collect();
    sqlx::query_as(
        "SELECT x.i, e.id AS estado, e.grupo::text AS grupo, \
                (SELECT h.id FROM pedidos.historial_estado h \
                 WHERE h.empresa_id = $1 AND h.pedido_id = x.pedido AND h.grupo_anterior = 'pendiente_confirmacion' \
                   AND (h.grupo = 'cancelado') = (e.grupo = 'cancelado') \
                   AND h.ocurrido_en BETWEEN x.ocurrido - interval '1 day' AND x.ocurrido + interval '1 day' \
                 ORDER BY abs(extract(epoch FROM h.ocurrido_en - x.ocurrido)), h.estado_externo_id = e.id DESC, h.id \
                 LIMIT 1) AS historial \
         FROM (SELECT t.i, t.pedido, t.estado, (t.fecha || ' ' || t.hora)::timestamp AT TIME ZONE $3 AS ocurrido \
               FROM unnest($4::int[], $5::bigint[], $6::text[], $7::text[], $8::text[]) AS t (i, pedido, estado, fecha, hora)) x \
         LEFT JOIN pedidos.estado_externo e ON e.empresa_id = $1 AND e.origen = 'dropi' AND e.pais = $2 \
              AND nucleo.normalizar(e.nombre) = nucleo.normalizar(x.estado) \
         ORDER BY x.i",
    )
    .bind(d.empresa)
    .bind(&d.pais)
    .bind(&d.zona)
    .bind(&i)
    .bind(&pedido)
    .bind(&estado)
    .bind(&fecha)
    .bind(&hora)
    .fetch_all(c.conexion())
    .await
    .map_err(bd)
}

/// Cada salida de pendiente del Sheets: si la plataforma no la tenía, entra al historial como importada. Luego se
/// atribuye a quien la marcó en el Sheets (su última marca de ese pedido, como hacía el Apps Script) o queda sin
/// marcar. Las que la plataforma ya tenía sin marcar (nadie marcaba allí mientras el equipo seguía en el Sheets)
/// pasan a quien las marcó.
pub(crate) async fn cambios(
    c: &mut UnidadDeTrabajo,
    d: &Destino,
    cambios: &[CambioLegado],
    pedidos: &HashMap<i64, i64>,
    personas: &Personas,
    informe: &mut Informe,
) -> Resultado<()> {
    let mut filas: Vec<(&CambioLegado, i64, Option<i64>)> = Vec::new();
    for x in cambios {
        let Some(&pedido) = pedidos.get(&x.pedido) else {
            informe.omitida(Pestana::Cambios, SIN_PEDIDO);
            continue;
        };
        filas.push((
            x,
            pedido,
            x.persona.as_ref().and_then(|p| personas.get(p).copied()),
        ));
    }
    if filas.is_empty() {
        return Ok(());
    }
    let todos: Vec<usize> = (0..filas.len()).collect();
    let mut usadas = HashSet::new();
    let (mut salidas, mut nuevas) = (Vec::new(), Vec::new());
    for x in emparejar(c, d, &filas, &todos).await? {
        let i = x.indice();
        let (Some(estado), Some(grupo), historial) = (x.estado, x.grupo, x.historial) else {
            informe.omitida(Pestana::Cambios, "con un estado que la plataforma no conoce");
            continue;
        };
        if grupo == "pendiente_confirmacion" {
            informe.omitida(
                Pestana::Cambios,
                "a un estado que en la plataforma es de pendientes",
            );
            continue;
        }
        match historial {
            Some(h) if !usadas.insert(h) => informe.omitida(Pestana::Cambios, "repetidos (la misma salida)"),
            Some(h) => {
                salidas.push((h, filas[i].2));
                informe.conteo(Pestana::Cambios).ya_estaban += 1;
            }
            None => nuevas.push((i, estado)),
        }
    }
    if !nuevas.is_empty() {
        let pedido: Vec<i64> = nuevas.iter().map(|(i, _)| filas[*i].1).collect();
        let estado: Vec<i64> = nuevas.iter().map(|(_, estado)| *estado).collect();
        let fecha: Vec<&str> = nuevas.iter().map(|(i, _)| filas[*i].0.fecha.as_str()).collect();
        let hora: Vec<&str> = nuevas.iter().map(|(i, _)| filas[*i].0.hora.as_str()).collect();
        sqlx::query(
            "INSERT INTO pedidos.historial_estado (empresa_id, pedido_id, estado_externo_id, grupo, grupo_anterior, \
                    ocurrido_en, fecha, importado) \
             SELECT $1, x.pedido, e.id, e.grupo, 'pendiente_confirmacion', x.ocurrido, (x.ocurrido AT TIME ZONE $2)::date, true \
             FROM (SELECT t.pedido, t.estado, (t.fecha || ' ' || t.hora)::timestamp AT TIME ZONE $2 AS ocurrido \
                   FROM unnest($3::bigint[], $4::bigint[], $5::text[], $6::text[]) AS t (pedido, estado, fecha, hora)) x \
             JOIN pedidos.estado_externo e ON e.empresa_id = $1 AND e.id = x.estado",
        )
        .bind(d.empresa)
        .bind(&d.zona)
        .bind(&pedido)
        .bind(&estado)
        .bind(&fecha)
        .bind(&hora)
        .execute(c.conexion())
        .await
        .map_err(bd)?;
        // Cada una encuentra ahora la fila que se acaba de crear (a cero segundos).
        let indices: Vec<usize> = nuevas.iter().map(|(i, _)| *i).collect();
        for x in emparejar(c, d, &filas, &indices).await? {
            match x.historial {
                Some(h) if usadas.insert(h) => {
                    salidas.push((h, filas[x.indice()].2));
                    informe.conteo(Pestana::Cambios).importadas += 1;
                }
                _ => informe.omitida(Pestana::Cambios, "repetidos (la misma salida)"),
            }
        }
    }
    if salidas.is_empty() {
        return Ok(());
    }
    let (historial, usuario): (Vec<i64>, Vec<Option<i64>>) = salidas.into_iter().unzip();
    // La marca de la persona: su última gestión confirmada o cancelada del pedido (si marcó tarde, la de hasta un
    // día después de la salida).
    sqlx::query(
        "INSERT INTO gestion.atribucion (historial_estado_id, empresa_id, pedido_id, resultado, usuario_id, gestion_id, \
                ocurrido_en, fecha_operacion) \
         SELECT h.id, $1, h.pedido_id, (CASE WHEN h.grupo = 'cancelado' THEN 'cancelado' ELSE 'confirmado' END)::gestion.resultado, \
                m.usuario_id, m.id, h.ocurrido_en, (h.ocurrido_en AT TIME ZONE $2)::date \
         FROM unnest($3::bigint[], $4::bigint[]) AS x (historial, usuario) \
         JOIN pedidos.historial_estado h ON h.empresa_id = $1 AND h.id = x.historial \
         LEFT JOIN LATERAL (SELECT g.id, g.usuario_id FROM gestion.gestion g \
                            WHERE g.empresa_id = $1 AND g.pedido_id = h.pedido_id AND g.usuario_id = x.usuario \
                              AND g.anulada_en IS NULL AND g.resultado IN ('confirmado', 'cancelado') \
                            ORDER BY g.registrada_en <= h.ocurrido_en + interval '1 day' DESC, g.registrada_en DESC, g.id DESC \
                            LIMIT 1) m ON true \
         ON CONFLICT (historial_estado_id) DO NOTHING",
    )
    .bind(d.empresa)
    .bind(&d.zona)
    .bind(&historial)
    .bind(&usuario)
    .execute(c.conexion())
    .await
    .map_err(bd)?;
    let reatribuidas = sqlx::query(
        "WITH m AS ( \
           SELECT a.historial_estado_id AS historial, g.id AS gestion, g.usuario_id \
           FROM unnest($2::bigint[], $3::bigint[]) AS x (historial, usuario) \
           JOIN gestion.atribucion a ON a.empresa_id = $1 AND a.historial_estado_id = x.historial AND a.usuario_id IS NULL \
           CROSS JOIN LATERAL (SELECT g.id, g.usuario_id FROM gestion.gestion g \
                               WHERE g.empresa_id = $1 AND g.pedido_id = a.pedido_id AND g.usuario_id = x.usuario \
                                 AND g.anulada_en IS NULL AND g.resultado IN ('confirmado', 'cancelado') \
                               ORDER BY g.registrada_en <= a.ocurrido_en + interval '1 day' DESC, g.registrada_en DESC, \
                                        g.id DESC \
                               LIMIT 1) g) \
         UPDATE gestion.atribucion a SET usuario_id = m.usuario_id, gestion_id = m.gestion \
         FROM m WHERE a.empresa_id = $1 AND a.historial_estado_id = m.historial",
    )
    .bind(d.empresa)
    .bind(&historial)
    .bind(&usuario)
    .execute(c.conexion())
    .await
    .map_err(bd)?
    .rows_affected();
    let (marcadas, sin_marcar, sin_su_marca): (i64, i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE a.usuario_id IS NOT NULL), count(*) FILTER (WHERE a.usuario_id IS NULL), \
                count(*) FILTER (WHERE a.usuario_id IS NULL AND x.usuario IS NOT NULL) \
         FROM unnest($2::bigint[], $3::bigint[]) AS x (historial, usuario) \
         JOIN gestion.atribucion a ON a.empresa_id = $1 AND a.historial_estado_id = x.historial",
    )
    .bind(d.empresa)
    .bind(&historial)
    .bind(&usuario)
    .fetch_one(c.conexion())
    .await
    .map_err(bd)?;
    informe.nota(
        Pestana::Cambios,
        format!("A nombre de quien las marcó: {marcadas} · sin marcar: {sin_marcar}"),
    );
    if reatribuidas > 0 {
        informe.nota(
            Pestana::Cambios,
            format!("{reatribuidas} que la plataforma tenía sin marcar quedan a nombre de quien las marcó en el Sheets"),
        );
    }
    if sin_su_marca > 0 {
        informe.nota(
            Pestana::Cambios,
            format!(
                "{sin_su_marca} con persona en el Sheets quedan sin marcar: esa persona no tiene una gestión \
                 confirmada o cancelada del pedido"
            ),
        );
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// Cortes
// ---------------------------------------------------------------------------------------------------------------

const CIFRAS_DEL_CORTE: [&str; 16] = [
    "pendientes",
    "verde",
    "amarillo",
    "naranja",
    "rojo",
    "creados_dia",
    "confirmados_de_creados",
    "cancelados_de_creados",
    "por_despachar",
    "en_camino",
    "en_oficina",
    "novedad",
    "entregados_dia",
    "devoluciones_dia",
    "confirmados_dia",
    "cancelados_dia",
];

const CIFRAS_DE_LA_FILA: [&str; 7] = [
    "gestionados_corte",
    "gestionados_dia",
    "registros_dia",
    "confirmados_corte",
    "cancelados_corte",
    "confirmados_dia",
    "cancelados_dia",
];

fn con_cifras(mut objeto: Map<String, Value>, nombres: &[&str], cifras: &[i64]) -> Value {
    for (nombre, cifra) in nombres.iter().zip(cifras) {
        objeto.insert((*nombre).to_owned(), json!(cifra));
    }
    Value::Object(objeto)
}

/// Los cortes programados, como fotos: con sus cifras de entonces. Los tomados a mano ya se omitieron al leer.
pub(crate) async fn cortes(
    c: &mut UnidadDeTrabajo,
    d: &Destino,
    cortes: &[CorteLegado],
    personas: &Personas,
    informe: &mut Informe,
) -> Resultado<()> {
    let mut validos = Vec::new();
    for corte in cortes {
        let [pendientes, verde, amarillo, naranja, rojo, ..] = corte.cifras;
        if verde + amarillo + naranja + rojo == pendientes {
            validos.push(corte);
        } else {
            informe.omitidas(
                Pestana::Cortes,
                "de cortes cuyo semáforo no suma los pendientes",
                corte.filas_del_sheets,
            );
        }
    }
    if validos.is_empty() {
        return Ok(());
    }
    let datos: Vec<Value> = validos
        .iter()
        .map(|k| {
            let mut objeto = Map::new();
            objeto.insert("tipo".into(), json!(k.tipo));
            objeto.insert("fecha".into(), json!(k.fecha));
            objeto.insert("programada".into(), json!(k.hora_programada));
            objeto.insert("tomada".into(), json!(k.hora_real));
            con_cifras(objeto, &CIFRAS_DEL_CORTE, &k.cifras)
        })
        .collect();
    let nuevos: Vec<(i64, String, String, String)> = sqlx::query_as(
        "INSERT INTO cortes.corte (empresa_id, tipo, fecha, hora_programada, tomado_en, pendientes, verde, amarillo, \
                naranja, rojo, creados_dia, confirmados_de_creados, cancelados_de_creados, por_despachar, en_camino, \
                en_oficina, novedad, entregados_dia, devoluciones_dia, confirmados_dia, cancelados_dia) \
         SELECT $1, x.tipo::cortes.tipo, x.fecha, x.programada, (x.fecha + x.tomada) AT TIME ZONE $2, x.pendientes, \
                x.verde, x.amarillo, x.naranja, x.rojo, x.creados_dia, x.confirmados_de_creados, \
                x.cancelados_de_creados, x.por_despachar, x.en_camino, x.en_oficina, x.novedad, x.entregados_dia, \
                x.devoluciones_dia, x.confirmados_dia, x.cancelados_dia \
         FROM jsonb_to_recordset($3) AS x (tipo text, fecha date, programada time, tomada time, pendientes int, \
              verde int, amarillo int, naranja int, rojo int, creados_dia int, confirmados_de_creados int, \
              cancelados_de_creados int, por_despachar int, en_camino int, en_oficina int, novedad int, \
              entregados_dia int, devoluciones_dia int, confirmados_dia int, cancelados_dia int) \
         ON CONFLICT ON CONSTRAINT corte_programado_uk DO NOTHING \
         RETURNING id, tipo::text, to_char(fecha, 'YYYY-MM-DD'), to_char(hora_programada, 'HH24:MI')",
    )
    .bind(d.empresa)
    .bind(&d.zona)
    .bind(Json(&datos))
    .fetch_all(c.conexion())
    .await
    .map_err(bd)?;
    let ids: HashMap<(String, String, String), i64> = nuevos
        .into_iter()
        .map(|(id, tipo, fecha, hora)| ((tipo, fecha, hora), id))
        .collect();
    let mut filas = Vec::new();
    let (mut importadas, mut ya_estaban, mut sin_persona) = (0, 0, 0);
    for k in &validos {
        let clave = (k.tipo.to_owned(), k.fecha.clone(), k.hora_programada.clone());
        let Some(&id) = ids.get(&clave) else {
            ya_estaban += k.filas_del_sheets;
            continue;
        };
        importadas += k.filas_del_sheets;
        for f in &k.filas {
            let usuario = match &f.persona {
                None => None,
                Some(p) => match personas.get(p) {
                    Some(u) => Some(*u),
                    None => {
                        sin_persona += 1;
                        continue;
                    }
                },
            };
            let mut objeto = Map::new();
            objeto.insert("corte".into(), json!(id));
            objeto.insert("fila".into(), json!(f.fila));
            objeto.insert("usuario".into(), json!(usuario));
            objeto.insert("resultados".into(), json!(f.resultados));
            filas.push(con_cifras(objeto, &CIFRAS_DE_LA_FILA, &f.cifras));
        }
    }
    let cuentas = informe.conteo(Pestana::Cortes);
    cuentas.importadas += importadas.saturating_sub(sin_persona);
    cuentas.ya_estaban += ya_estaban;
    informe.omitidas(Pestana::Cortes, SIN_PERSONA, sin_persona);
    let cortes_nuevos = ids.len();
    if cortes_nuevos > 0 {
        informe.nota(
            Pestana::Cortes,
            format!("{cortes_nuevos} cortes nuevos (cada uno reúne varias filas del Sheets)"),
        );
    }
    if filas.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO cortes.corte_persona (empresa_id, corte_id, fila, usuario_id, gestionados_corte, gestionados_dia, \
                registros_dia, confirmados_corte, cancelados_corte, confirmados_dia, cancelados_dia, resultados) \
         SELECT $1, x.corte, x.fila::cortes.fila, x.usuario, x.gestionados_corte, x.gestionados_dia, x.registros_dia, \
                x.confirmados_corte, x.cancelados_corte, x.confirmados_dia, x.cancelados_dia, \
                coalesce(x.resultados, '{}'::jsonb) \
         FROM jsonb_to_recordset($2) AS x (corte bigint, fila text, usuario bigint, gestionados_corte int, \
              gestionados_dia int, registros_dia int, confirmados_corte int, cancelados_corte int, \
              confirmados_dia int, cancelados_dia int, resultados jsonb) \
         ON CONFLICT DO NOTHING",
    )
    .bind(d.empresa)
    .bind(Json(&filas))
    .execute(c.conexion())
    .await
    .map_err(bd)?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// Productos y envíos
// ---------------------------------------------------------------------------------------------------------------

/// Los productos que la empresa aún no tiene (por nombre), con su proveedor, sus IDs de Dropi y sus precios por
/// cantidad vigentes desde el primer día del historial; luego las líneas de los pedidos quedan con su producto
/// (PED-08). Los que ya están no se tocan: pudieron editarse en la plataforma.
pub(crate) async fn productos(
    c: &mut UnidadDeTrabajo,
    d: &Destino,
    productos: &[ProductoLegado],
    informe: &mut Informe,
) -> Resultado<()> {
    if productos.is_empty() {
        return Ok(());
    }
    let mut proveedores: Vec<(&str, Option<&str>)> = Vec::new();
    for p in productos {
        if let Some(nombre) = p.proveedor.as_deref()
            && !proveedores.iter().any(|(n, _)| n.eq_ignore_ascii_case(nombre))
        {
            proveedores.push((nombre, p.proveedor_id.as_deref()));
        }
    }
    let (nombres_de_proveedores, ids_de_proveedores): (Vec<&str>, Vec<Option<&str>>) =
        proveedores.into_iter().unzip();
    sqlx::query(
        "INSERT INTO productos.proveedor (empresa_id, nombre, id_externo) \
         SELECT $1, p.nombre, p.id FROM unnest($2::text[], $3::text[]) AS p (nombre, id) ON CONFLICT DO NOTHING",
    )
    .bind(d.empresa)
    .bind(&nombres_de_proveedores)
    .bind(&ids_de_proveedores)
    .execute(c.conexion())
    .await
    .map_err(bd)?;
    let desde: String = sqlx::query_scalar(
        "SELECT to_char(coalesce(least((SELECT min(historial_desde) FROM dropi.cuenta WHERE empresa_id = $1), \
                                       (SELECT min(fecha_creacion) FROM pedidos.pedido WHERE empresa_id = $1)), \
                                 current_date), 'YYYY-MM-DD')",
    )
    .bind(d.empresa)
    .fetch_one(c.conexion())
    .await
    .map_err(bd)?;
    let nombres: Vec<String> = productos.iter().map(|p| p.nombre.clone()).collect();
    let normalizados = normalizar(c, &nombres).await?;
    let existentes: Vec<String> = sqlx::query_scalar(
        "SELECT nucleo.normalizar(nombre) FROM productos.producto WHERE empresa_id = $1 AND pais = 'CO'",
    )
    .bind(d.empresa)
    .fetch_all(c.conexion())
    .await
    .map_err(bd)?;
    let mut existentes: HashSet<String> = existentes.into_iter().collect();
    let (mut ids_ajenos, mut lineas) = (0, 0);
    for p in productos {
        let clave = normalizados.get(&p.nombre).cloned().unwrap_or_default();
        if !existentes.insert(clave) {
            informe.conteo(Pestana::Productos).ya_estaban += 1;
            continue;
        }
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO productos.producto (empresa_id, pais, nombre, especificaciones, proveedor_id) \
             VALUES ($1, 'CO', $2, $3, (SELECT id FROM productos.proveedor \
                                  WHERE empresa_id = $1 AND nucleo.normalizar(nombre) = nucleo.normalizar($4))) \
             RETURNING id",
        )
        .bind(d.empresa)
        .bind(&p.nombre)
        .bind(p.especificaciones.as_deref())
        .bind(p.proveedor.as_deref())
        .fetch_one(c.conexion())
        .await
        .map_err(bd)?;
        // Un ID de Dropi es de un solo producto de la empresa en su país (el Sheets era de Colombia): si ya es de
        // otro, se queda con ese.
        let propios: Vec<i64> = sqlx::query_scalar(
            "INSERT INTO productos.id_externo (empresa_id, pais, id_externo, producto_id) \
             SELECT DISTINCT $1, 'CO', x, $2 FROM unnest($3::bigint[]) AS x ON CONFLICT DO NOTHING RETURNING id_externo",
        )
        .bind(d.empresa)
        .bind(id)
        .bind(&p.ids)
        .fetch_all(c.conexion())
        .await
        .map_err(bd)?;
        ids_ajenos += p
            .ids
            .iter()
            .collect::<HashSet<_>>()
            .len()
            .saturating_sub(propios.len());
        let (cantidades, precios): (Vec<i16>, Vec<i64>) =
            (1_i16..).zip(p.precios).filter(|(_, precio)| *precio > 0).unzip();
        sqlx::query(
            "INSERT INTO productos.precio (empresa_id, producto_id, cantidad, precio, vigencia) \
             SELECT $1, $2, n.cantidad, n.precio, daterange($3::date, NULL) \
             FROM unnest($4::smallint[], $5::bigint[]) AS n (cantidad, precio)",
        )
        .bind(d.empresa)
        .bind(id)
        .bind(&desde)
        .bind(&cantidades)
        .bind(&precios)
        .execute(c.conexion())
        .await
        .map_err(bd)?;
        lineas +=
            pedidos::api::relacionar_producto(c, IdEmpresa::nuevo(d.empresa), id, "CO", &p.nombre, &propios)
                .await
                .map_err(|e| format!("No se pudieron relacionar los pedidos de «{}»: {e}", p.nombre))?;
        informe.conteo(Pestana::Productos).importadas += 1;
    }
    if informe.conteo(Pestana::Productos).importadas > 0 {
        informe.nota(
            Pestana::Productos,
            format!(
                "Precios vigentes desde el {desde}. Líneas de pedidos que quedan con su producto: {lineas}"
            ),
        );
    }
    if ids_ajenos > 0 {
        informe.nota(
            Pestana::Productos,
            format!("IDs de Dropi que ya eran de otro producto (se quedan con ese): {ids_ajenos}"),
        );
    }
    Ok(())
}

#[derive(Debug, sqlx::FromRow)]
struct Recomendacion {
    id: i64,
    /// `None`: la ciudad solo tiene la de algunos productos.
    transportadora_id: Option<i16>,
    alterna_id: Option<i16>,
    nota: Option<String>,
    /// Viene de ejemplo con la plataforma y nadie la ha editado.
    de_ejemplo: bool,
}

/// La transportadora recomendada de cada ciudad. Las que la plataforma trae de ejemplo y nadie ha editado toman
/// la del Sheets; las que ya se editaron en la plataforma se dejan.
pub(crate) async fn recomendaciones(
    c: &mut UnidadDeTrabajo,
    d: &Destino,
    filas: &[RecomendacionLegada],
    informe: &mut Informe,
) -> Resultado<()> {
    let mut actualizadas = 0;
    for r in filas {
        let (municipio, principal, alterna): (Option<i32>, Option<i16>, Option<i16>) = sqlx::query_as(
            "SELECT envios.resolver_municipio($1, '', $2), envios.resolver_transportadora($1, $3), \
                    envios.resolver_transportadora($1, $4)",
        )
        .bind(&d.pais)
        .bind(&r.ciudad)
        .bind(&r.transportadora)
        .bind(r.alterna.as_deref())
        .fetch_one(c.conexion())
        .await
        .map_err(bd)?;
        let Some(principal) = principal else {
            informe.omitida(
                Pestana::Transportadoras,
                "con una transportadora que la plataforma no conoce",
            );
            continue;
        };
        let alterna = alterna.filter(|a| *a != principal);
        let actual: Option<Recomendacion> = sqlx::query_as(
            "SELECT id, transportadora_id, alterna_id, nota, version = 1 AND actualizado_por IS NULL AS de_ejemplo \
             FROM envios.recomendacion \
             WHERE empresa_id = $1 AND (nucleo.normalizar(ciudad) = nucleo.normalizar($2) OR municipio_id = $3) \
             ORDER BY nucleo.normalizar(ciudad) = nucleo.normalizar($2) DESC LIMIT 1",
        )
        .bind(d.empresa)
        .bind(&r.ciudad)
        .bind(municipio)
        .fetch_optional(c.conexion())
        .await
        .map_err(bd)?;
        match actual {
            None => {
                sqlx::query(
                    "INSERT INTO envios.recomendacion (empresa_id, ciudad, municipio_id, transportadora_id, alterna_id, nota) \
                     VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT DO NOTHING",
                )
                .bind(d.empresa)
                .bind(&r.ciudad)
                .bind(municipio)
                .bind(principal)
                .bind(alterna)
                .bind(r.nota.as_deref())
                .execute(c.conexion())
                .await
                .map_err(bd)?;
                informe.conteo(Pestana::Transportadoras).importadas += 1;
            }
            Some(a)
                if (a.transportadora_id, a.alterna_id, a.nota.as_deref())
                    == (Some(principal), alterna, r.nota.as_deref()) =>
            {
                informe.conteo(Pestana::Transportadoras).ya_estaban += 1;
            }
            Some(Recomendacion {
                id, de_ejemplo: true, ..
            }) => {
                sqlx::query(
                    "UPDATE envios.recomendacion SET transportadora_id = $3, alterna_id = $4, nota = $5, \
                            version = version + 1 \
                     WHERE empresa_id = $1 AND id = $2",
                )
                .bind(d.empresa)
                .bind(id)
                .bind(principal)
                .bind(alterna)
                .bind(r.nota.as_deref())
                .execute(c.conexion())
                .await
                .map_err(bd)?;
                actualizadas += 1;
                informe.conteo(Pestana::Transportadoras).importadas += 1;
            }
            Some(_) => informe.omitida(
                Pestana::Transportadoras,
                "de ciudades que ya se editaron en la plataforma (se deja lo de la plataforma)",
            ),
        }
    }
    if actualizadas > 0 {
        informe.nota(
            Pestana::Transportadoras,
            format!("Ciudades de ejemplo de la plataforma que toman lo del Sheets: {actualizadas}"),
        );
    }
    Ok(())
}

/// Las oficinas que la empresa no tiene. Una oficina ya está si coincide toda la dirección o, en el mismo
/// municipio, su última parte (la calle de «RECLAMA EN OFICINA - AGE/ANDES/ANT/COL/KR 51 50 87»): así no se
/// repiten las de ejemplo de la plataforma, que vienen depuradas.
pub(crate) async fn oficinas(
    c: &mut UnidadDeTrabajo,
    d: &Destino,
    filas: &[OficinaLegada],
    informe: &mut Informe,
) -> Resultado<()> {
    if filas.is_empty() {
        return Ok(());
    }
    let departamento: Vec<&str> = filas.iter().map(|o| o.departamento.as_str()).collect();
    let ciudad: Vec<&str> = filas.iter().map(|o| o.ciudad.as_str()).collect();
    let direccion: Vec<&str> = filas.iter().map(|o| o.direccion.as_str()).collect();
    let transportadora: Vec<Option<&str>> = filas.iter().map(|o| o.transportadora.as_deref()).collect();
    let nota: Vec<Option<&str>> = filas.iter().map(|o| o.nota.as_deref()).collect();
    let nuevas: Vec<(String, String)> = sqlx::query_as(
        "INSERT INTO envios.oficina (empresa_id, departamento, ciudad, municipio_id, direccion, transportadora_id, nota) \
         SELECT $1, o.departamento, o.ciudad, o.municipio, o.direccion, envios.resolver_transportadora($2, o.transportadora), \
                o.nota \
         FROM (SELECT t.*, envios.resolver_municipio($2, t.departamento, t.ciudad) AS municipio \
               FROM unnest($3::text[], $4::text[], $5::text[], $6::text[], $7::text[]) \
                    AS t (departamento, ciudad, direccion, transportadora, nota)) o \
         WHERE NOT EXISTS (SELECT 1 FROM envios.oficina x \
                           WHERE x.empresa_id = $1 AND x.municipio_id = o.municipio \
                             AND nucleo.normalizar(split_part(x.direccion, '/', -1)) \
                                 = nucleo.normalizar(split_part(o.direccion, '/', -1))) \
         ON CONFLICT DO NOTHING \
         RETURNING ciudad, direccion",
    )
    .bind(d.empresa)
    .bind(&d.pais)
    .bind(&departamento)
    .bind(&ciudad)
    .bind(&direccion)
    .bind(&transportadora)
    .bind(&nota)
    .fetch_all(c.conexion())
    .await
    .map_err(bd)?;
    let conteo = informe.conteo(Pestana::Oficinas);
    conteo.importadas += nuevas.len();
    conteo.ya_estaban += filas.len().saturating_sub(nuevas.len());
    if !nuevas.is_empty() {
        let mut nota = format!(
            "Nuevas (revíselas en Envíos): {}",
            nuevas
                .iter()
                .take(10)
                .map(|(c, d)| format!("{c}: {d}"))
                .collect::<Vec<_>>()
                .join("; ")
        );
        if nuevas.len() > 10 {
            nota.push_str(&format!("; y {} más", nuevas.len() - 10));
        }
        informe.nota(Pestana::Oficinas, nota);
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// Comparación y auditoría
// ---------------------------------------------------------------------------------------------------------------

/// Los días con diferencias que se listan uno por uno.
const DIAS_A_LISTAR: usize = 15;

/// Los pedidos de «Pedidos Dropi» por día de creación contra los de la plataforma (sin los retirados de Dropi).
pub(crate) async fn comparar_pedidos(
    c: &mut UnidadDeTrabajo,
    d: &Destino,
    hoja: &BTreeMap<String, i64>,
    informe: &mut Informe,
) -> Resultado<()> {
    let (Some(desde), Some(hasta)) = (hoja.keys().next(), hoja.keys().next_back()) else {
        return Ok(());
    };
    let filas: Vec<(String, i64)> = sqlx::query_as(
        "SELECT to_char(fecha_creacion, 'YYYY-MM-DD'), count(*) FROM pedidos.pedido \
         WHERE empresa_id = $1 AND fuente_id = $2 AND retirado_en IS NULL AND fecha_creacion BETWEEN $3::date AND $4::date \
         GROUP BY fecha_creacion",
    )
    .bind(d.empresa)
    .bind(d.fuente)
    .bind(desde)
    .bind(hasta)
    .fetch_all(c.conexion())
    .await
    .map_err(bd)?;
    let plataforma: BTreeMap<String, i64> = filas.into_iter().collect();
    let dias: BTreeSet<&String> = hoja.keys().chain(plataforma.keys()).collect();
    let mut distintos = Vec::new();
    for dia in &dias {
        let (en_hoja, en_plataforma) = (
            hoja.get(*dia).copied().unwrap_or(0),
            plataforma.get(*dia).copied().unwrap_or(0),
        );
        if en_hoja != en_plataforma {
            distintos.push(format!(
                "{dia}: {en_hoja} en la hoja, {en_plataforma} en la plataforma"
            ));
        }
    }
    informe.comparacion_pedidos.push(format!(
        "Del {desde} al {hasta}: {} en la hoja, {} en la plataforma; {} días iguales y {} con diferencias",
        hoja.values().sum::<i64>(),
        plataforma.values().sum::<i64>(),
        dias.len() - distintos.len(),
        distintos.len()
    ));
    let total = distintos.len();
    informe
        .comparacion_pedidos
        .extend(distintos.into_iter().take(DIAS_A_LISTAR));
    if total > DIAS_A_LISTAR {
        informe
            .comparacion_pedidos
            .push(format!("… y {} días más", total - DIAS_A_LISTAR));
    }
    Ok(())
}

/// Una entrada en la auditoría de la empresa con las cuentas del informe (sin datos de clientes).
pub(crate) async fn auditar(c: &mut UnidadDeTrabajo, d: &Destino, informe: &Informe) -> Resultado<()> {
    let pestanas: Map<String, Value> = informe
        .pestanas
        .iter()
        .map(|(pestana, cuentas)| {
            (
                pestana.nombre().to_owned(),
                json!({ "leidas": cuentas.leidas, "importadas": cuentas.importadas, "ya_estaban": cuentas.ya_estaban }),
            )
        })
        .collect();
    let entrada = EntradaAuditoria::nueva("importacion", "sheets.importado", "empresa", d.empresa)
        .en_empresa(IdEmpresa::nuevo(d.empresa))
        .despues(json!({
            "pestanas": pestanas,
            "cuentas_nuevas": informe.cuentas_nuevas.len(),
            "personas_sin_cuenta": informe.personas_sin_cuenta.len(),
        }));
    AuditoriaPg
        .registrar(c, entrada)
        .await
        .map_err(|e| format!("No se pudo registrar en la auditoría: {e}"))
}
