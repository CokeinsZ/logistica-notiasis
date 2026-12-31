//! EMP-19 · La exportación de todos los datos de una empresa (la portabilidad, antes de cerrarla): `GET
//! /api/v1/empresa/exportacion` (solo el propietario) y `notiasis exportar-empresa --empresa <id> --archivo <ruta.zip>`
//! (para una empresa inhabilitada o cerrada, cuyo equipo ya no entra: el contrato de transmisión, cláusula 14.3,
//! promete entregarle una copia de sus datos). Guía: docs/diseno/acceso-y-empresas.md §3.1.
//!
//! Un ZIP con un CSV por tabla, que cada módulo escribe por su API y sin secretos (ni contraseñas ni tokens), los
//! comprobantes de los anticipos tal como se subieron y un `LEEME.txt` que explica cada archivo. Todo sale de una
//! sola foto de la base (`REPEATABLE READ`): los archivos no se contradicen aunque la sincronización siga
//! trabajando. Los CSV se arman antes de responder (si la base falla, se responde un error y no un ZIP a medias); el
//! ZIP se escribe mientras se manda, un archivo a la vez, así los comprobantes nunca están todos en memoria. Queda en
//! la auditoría (`empresa.exportada`, solo cuentas).
//!
//! Corre en el contenedor de la API: es el que tiene la carpeta de los comprobantes.

use std::fmt::Write as _;
use std::io::{self, Write as _};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use archivos::api::ArchivoGuardado;
use auditoria::api::{Auditar, AuditoriaPg, EntradaAuditoria};
use axum::body::Body;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use nucleo::texto::normalizar;
use nucleo::{Alcance, ErrorPersistencia, IdEmpresa, IdUsuario};
use plataforma::base_datos::{UnidadDeTrabajo, a_error_persistencia};
use plataforma::configuracion::{DIRECTORIO_ARCHIVOS_POR_DEFECTO, leer_entorno};
use plataforma::exportacion::{ArchivoExportado, EscritorZip, ZipDemasiadoGrande};
use plataforma::http::{ConEmpresa, ContextoDeAcceso, ErrorHttp};
use serde_json::json;
use sqlx::PgPool;
use tokio::runtime::Handle;
use tokio::sync::{Semaphore, mpsc};

use crate::{SALIDA_USO, consola};

const USO: &str = "Uso: notiasis exportar-empresa --empresa <id> --archivo <ruta.zip>";

/// Cuántas exportaciones se arman a la vez en toda la plataforma: cada una tiene sus CSV en memoria.
const A_LA_VEZ: usize = 2;

/// Lo que necesita la ruta de la exportación.
#[derive(Debug, Clone)]
pub struct Exportaciones {
    pool: PgPool,
    /// La carpeta de los comprobantes.
    carpeta: PathBuf,
    en_curso: Arc<Semaphore>,
}

impl Exportaciones {
    pub fn nuevas(pool: PgPool, carpeta: PathBuf) -> Self {
        Self {
            pool,
            carpeta,
            en_curso: Arc::new(Semaphore::new(A_LA_VEZ)),
        }
    }
}

/// Quién pide la exportación (para la auditoría).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Solicitante {
    /// El propietario, desde la aplicación.
    Propietario { usuario: IdUsuario, ip: IpAddr },
    /// La consola del servidor (`notiasis exportar-empresa`).
    Consola,
}

/// Por qué no se pudo preparar la exportación.
#[derive(Debug, thiserror::Error)]
pub enum ErrorExportacion {
    #[error("La empresa {0} no existe.")]
    NoExiste(i64),
    #[error("Error de la base de datos: {0}")]
    Persistencia(#[from] ErrorPersistencia),
}

/// Lo que sale de la base para una exportación: los CSV y los comprobantes por leer del disco.
#[derive(Debug)]
pub struct Exportacion {
    pub empresa: IdEmpresa,
    pub nombre: String,
    /// Cuándo se tomó la foto, en la hora de la empresa.
    pub tomada: DateTime,
    /// La zona horaria de la empresa (su nombre IANA).
    pub zona: String,
    /// La zona en que van las fechas de los CSV (la de la empresa, si PostgreSQL la conoce).
    pub zona_de_las_fechas: String,
    pub archivos: Vec<ArchivoExportado>,
    pub comprobantes: Vec<ArchivoGuardado>,
}

impl Exportacion {
    /// `notiasis-<empresa>-<día>.zip`, con el nombre de la empresa en minúsculas, sin tildes ni espacios.
    pub fn nombre_del_zip(&self) -> String {
        format!(
            "notiasis-{}-{}.zip",
            para_archivo(&self.nombre),
            self.tomada.date()
        )
    }
}

/// Un nombre para el de un archivo: letras y números ASCII con `-` entre palabras (40 caracteres a lo sumo).
fn para_archivo(nombre: &str) -> String {
    let mut salida = String::new();
    for letra in normalizar(nombre).chars() {
        if salida.len() >= 40 {
            break;
        }
        if letra.is_ascii_alphanumeric() {
            salida.push(letra);
        } else if !salida.is_empty() && !salida.ends_with('-') {
            salida.push('-');
        }
    }
    let salida = salida.trim_end_matches('-');
    if salida.is_empty() {
        "empresa".into()
    } else {
        salida.to_owned()
    }
}

/// Las fechas de los CSV en la hora de la empresa, con su diferencia con UTC (`2026-12-12 09:30:00-05`). Devuelve la
/// zona en que quedaron.
async fn fechas_en(c: &mut UnidadDeTrabajo, zona: &TimeZone) -> Result<String, ErrorPersistencia> {
    if let Some(nombre) = zona.iana_name() {
        // Solo si PostgreSQL la conoce: un nombre desconocido anularía la transacción.
        let conocida: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_timezone_names WHERE name = $1)")
                .bind(nombre)
                .fetch_one(c.conexion())
                .await
                .map_err(a_error_persistencia)?;
        if conocida {
            sqlx::query("SELECT set_config('TimeZone', $1, true)")
                .bind(nombre)
                .execute(c.conexion())
                .await
                .map_err(a_error_persistencia)?;
        }
    }
    sqlx::query_scalar("SELECT current_setting('TimeZone')")
        .fetch_one(c.conexion())
        .await
        .map_err(a_error_persistencia)
}

/// Toma la foto: los CSV de todos los módulos y la lista de los comprobantes, en una sola transacción `REPEATABLE
/// READ` y con las fechas en la zona horaria de la empresa. Deja la exportación en la auditoría.
pub async fn preparar(
    pool: &PgPool,
    empresa: IdEmpresa,
    solicitante: Solicitante,
) -> Result<Exportacion, ErrorExportacion> {
    let alcance = match solicitante {
        Solicitante::Propietario { usuario, .. } => Alcance::Empresa { empresa, usuario },
        Solicitante::Consola => Alcance::Sistema { empresa },
    };
    let mut c = UnidadDeTrabajo::iniciar_instantanea(pool, alcance)
        .await
        .map_err(a_error_persistencia)?;
    let nombre = empresas::api::nombre(&mut c, empresa).await?;
    if nombre.is_empty() {
        return Err(ErrorExportacion::NoExiste(empresa.valor()));
    }
    let zona = configuracion::api::zona_horaria(&mut c, empresa).await?;
    let zona_de_las_fechas = fechas_en(&mut c, &zona).await?;

    let mut csv = Vec::new();
    csv.extend(empresas::api::exportar(&mut c, empresa).await?);
    csv.extend(configuracion::api::exportar(&mut c, empresa).await?);
    csv.extend(dropi::api::exportar(&mut c, empresa).await?);
    csv.extend(pedidos::api::exportar(&mut c, empresa).await?);
    csv.extend(clientes::api::exportar(&mut c, empresa).await?);
    csv.extend(gestion::api::exportar(&mut c, empresa).await?);
    csv.extend(productos::api::exportar(&mut c, empresa).await?);
    csv.extend(envios::api::exportar(&mut c, empresa).await?);
    csv.extend(cortes::api::exportar(&mut c, empresa).await?);
    csv.extend(notificaciones::api::exportar(&mut c, empresa).await?);
    csv.extend(archivos::api::exportar(&mut c, empresa).await?);
    csv.extend(reportes::api::exportar(&mut c, empresa).await?);
    csv.extend(auditoria::api::exportar(&mut c, empresa).await?);
    let comprobantes = archivos::api::guardados(&mut c, empresa).await?;

    let filas: u64 = csv.iter().map(|archivo| archivo.filas).sum();
    let mut entrada = EntradaAuditoria::nueva("empresas", "empresa.exportada", "empresa", empresa.valor())
        .en_empresa(empresa)
        .despues(json!({
            "archivos": csv.len(),
            "filas": filas,
            "comprobantes": comprobantes.len(),
        }));
    if let Solicitante::Propietario { usuario, ip } = solicitante {
        entrada = entrada.por(usuario).desde(ip);
    }
    AuditoriaPg.registrar(&mut c, entrada).await?;
    c.confirmar().await.map_err(a_error_persistencia)?;

    Ok(Exportacion {
        empresa,
        nombre,
        tomada: zona.to_datetime(Timestamp::now()),
        zona: zona.iana_name().unwrap_or("UTC").to_owned(),
        zona_de_las_fechas,
        archivos: csv,
        comprobantes,
    })
}

/// Lo que quedó en el ZIP.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Resumen {
    pub csv: usize,
    pub filas: u64,
    pub comprobantes: usize,
    /// Los comprobantes (sus ids) que no estaban en el disco o no se pudieron leer.
    pub sin_contenido: Vec<i64>,
    pub bytes: u64,
}

/// Por qué no se terminó el ZIP.
#[derive(Debug, thiserror::Error)]
pub enum ErrorZip {
    #[error(transparent)]
    Grande(#[from] ZipDemasiadoGrande),
    /// Quien lo recibía ya no lo recibe: cerró la descarga o el disco falló.
    #[error("Se dejó de recibir el ZIP.")]
    Cortado,
}

/// Escribe el ZIP por partes y le pasa cada una a `enviar`, que devuelve `false` si ya no puede recibirla.
/// Bloquea (comprime y lee el disco): va en `spawn_blocking`, y con `runtime` lee los comprobantes de `carpeta`.
pub fn escribir_zip(
    exportacion: Exportacion,
    carpeta: &Path,
    runtime: &Handle,
    mut enviar: impl FnMut(Vec<u8>) -> bool,
) -> Result<Resumen, ErrorZip> {
    let Exportacion {
        nombre,
        tomada,
        zona,
        zona_de_las_fechas,
        archivos: csv,
        comprobantes,
        ..
    } = exportacion;
    let mut zip = EscritorZip::nuevo(
        tomada.year(),
        tomada.month(),
        tomada.day(),
        tomada.hour(),
        tomada.minute(),
    );
    let mut resumen = Resumen::default();
    let mut mandar = |parte: Vec<u8>| -> Result<u64, ErrorZip> {
        let bytes = parte.len() as u64;
        if enviar(parte) {
            Ok(bytes)
        } else {
            Err(ErrorZip::Cortado)
        }
    };

    let mut lista = Vec::with_capacity(csv.len());
    for archivo in csv {
        let parte = zip.archivo(&archivo.nombre, &archivo.contenido, true)?;
        resumen.csv += 1;
        resumen.filas += archivo.filas;
        lista.push((archivo.nombre, archivo.filas));
        resumen.bytes += mandar(parte)?;
    }
    for guardado in &comprobantes {
        match runtime.block_on(archivos::api::leer(carpeta, &guardado.ruta)) {
            Ok(Some(contenido)) => {
                let ruta = format!("comprobantes/{}.{}", guardado.id, guardado.extension);
                // Las imágenes y los PDF ya vienen comprimidos.
                let parte = zip.archivo(&ruta, &contenido, false)?;
                resumen.comprobantes += 1;
                resumen.bytes += mandar(parte)?;
            }
            Ok(None) => resumen.sin_contenido.push(guardado.id),
            Err(error) => {
                tracing::warn!(archivo = guardado.id, error = %error, "no se pudo leer un comprobante para la exportación");
                resumen.sin_contenido.push(guardado.id);
            }
        }
    }
    let texto = leeme(&nombre, (tomada, &zona), &zona_de_las_fechas, &lista, &resumen);
    let parte = zip.archivo("LEEME.txt", texto.as_bytes(), true)?;
    resumen.bytes += mandar(parte)?;
    let fin = zip.terminar()?;
    resumen.bytes += mandar(fin)?;
    Ok(resumen)
}

/// Qué es cada CSV, para el LEEME. Uno sin descripción sale igual (la prueba de la exportación la pide).
pub const DESCRIPCIONES: &[(&str, &str)] = &[
    ("empresa/empresa.csv", "La empresa: nombre, NIT, estado y fechas."),
    (
        "empresa/miembros.csv",
        "Las personas del equipo, también las que ya salieron: nombre, rol, si es el propietario y fechas. Su \
         usuario_id es el que aparece en los demás archivos.",
    ),
    (
        "empresa/permisos_de_miembros.csv",
        "Los permisos de cada persona.",
    ),
    (
        "empresa/perfiles.csv",
        "Los perfiles de permisos (p. ej. «Confirmador») que se aplican a las personas.",
    ),
    (
        "empresa/invitaciones.csv",
        "Las invitaciones al equipo, sin su enlace.",
    ),
    (
        "empresa/pausas_activas.csv",
        "Las pausas activas de quienes confirman: a quién, desde cuándo, hasta cuándo y quién la programó. Las que se \
         cancelaron o se terminaron antes de tiempo no están: quedan en auditoria/auditoria.csv.",
    ),
    (
        "configuracion/ajustes.csv",
        "Los ajustes de la empresa: zona horaria, monto del anticipo, alertas y demás.",
    ),
    (
        "dropi/cuentas.csv",
        "Las cuentas de Dropi conectadas, sin su token.",
    ),
    (
        "pedidos/fuentes.csv",
        "De dónde llegan los pedidos: una fuente por cuenta de Dropi.",
    ),
    (
        "pedidos/estados.csv",
        "Los estados de Dropi por país y el grupo de la plataforma en que cae cada uno.",
    ),
    (
        "pedidos/pedidos.csv",
        "Los pedidos: cliente, dirección, transportadora, guía, estado, valores y fechas.",
    ),
    (
        "pedidos/lineas.csv",
        "Los productos de cada pedido, con lo que cobra el proveedor por cada unidad (costo).",
    ),
    (
        "pedidos/dinero.csv",
        "Lo que dijo Dropi del dinero de cada pedido al pedirlo completo: lo que gana la tienda si se entrega y la \
         comisión.",
    ),
    (
        "pedidos/momentos.csv",
        "Cuándo se confirmó, salió, se entregó y se devolvió cada pedido, según su historial en Dropi.",
    ),
    (
        "pedidos/novedades.csv",
        "Cada novedad de cada pedido: cuándo entró en novedad, lo que reportó la transportadora, su motivo y cuándo se \
         solucionó en Dropi.",
    ),
    (
        "pedidos/motivos_de_novedad.csv",
        "Los motivos de novedad de la empresa, con las palabras que los reconocen en el texto de la novedad y su orden.",
    ),
    (
        "pedidos/historial_de_estados.csv",
        "Cada cambio de estado de cada pedido.",
    ),
    (
        "pedidos/retencion.csv",
        "Hasta qué día de creación se borraron los pedidos con más de 3 meses.",
    ),
    (
        "clientes/clientes.csv",
        "Los clientes, reconocidos por su celular.",
    ),
    (
        "clientes/marcas.csv",
        "Las marcas de los clientes (requiere anticipo, no despachar, fraude, preferente) con su motivo.",
    ),
    ("gestion/motivos.csv", "Los motivos de cancelación."),
    ("gestion/etiquetas.csv", "Las etiquetas de las notas."),
    (
        "gestion/gestiones.csv",
        "Cada vez que alguien del equipo marcó un pedido (confirmado, cancelado, volver a llamar…).",
    ),
    ("gestion/notas.csv", "Las notas de los pedidos."),
    ("gestion/etiquetas_de_notas.csv", "Qué etiquetas tiene cada nota."),
    (
        "gestion/atribuciones.csv",
        "A quién se atribuye cada salida de pendiente (el desempeño del equipo).",
    ),
    (
        "gestion/anticipos.csv",
        "Los anticipos recibidos, con su comprobante.",
    ),
    (
        "gestion/carteras.csv",
        "Qué país o cuenta de Dropi atiende cada persona.",
    ),
    (
        "gestion/asignaciones.csv",
        "Qué pedidos tiene tomados o repartidos cada persona.",
    ),
    ("productos/proveedores.csv", "Los proveedores."),
    ("productos/productos.csv", "Los productos."),
    (
        "productos/ids_en_dropi.csv",
        "El id de cada producto en el catálogo de Dropi de cada país.",
    ),
    (
        "productos/precios.csv",
        "Los precios de cada producto por cantidad, con su vigencia.",
    ),
    (
        "envios/transportadoras_de_la_empresa.csv",
        "Las transportadoras con que trabaja la empresa, con su nota.",
    ),
    (
        "envios/recomendaciones.csv",
        "La transportadora recomendada para cada ciudad.",
    ),
    (
        "envios/recomendaciones_por_producto.csv",
        "Los productos que van con otra transportadora en una ciudad.",
    ),
    (
        "envios/oficinas.csv",
        "Las oficinas de las transportadoras donde los clientes reclaman, con cuántos pedidos las usan.",
    ),
    (
        "envios/oficinas_propuestas.csv",
        "Las direcciones «reclama en oficina» que se repiten en los pedidos y aún no son una oficina.",
    ),
    (
        "envios/catalogo_de_transportadoras.csv",
        "El catálogo de transportadoras de la plataforma: para leer los transportadora_id.",
    ),
    (
        "envios/catalogo_de_municipios.csv",
        "El catálogo de municipios y departamentos de la plataforma: para leer los municipio_id.",
    ),
    ("cortes/horas.csv", "Las horas programadas de los cortes."),
    (
        "cortes/cortes.csv",
        "Los cortes: los números de la empresa a esa hora.",
    ),
    (
        "cortes/cortes_por_persona.csv",
        "Los números de cada persona en cada corte: los de todas las tiendas (fuente_id vacío) y, desde el \
         17/12/2026, también los de cada tienda.",
    ),
    (
        "notificaciones/plantillas.csv",
        "Las plantillas de los mensajes a los clientes.",
    ),
    (
        "notificaciones/productos_de_plantillas.csv",
        "Para qué productos del catálogo es cada plantilla (las que no aparecen son para todos).",
    ),
    (
        "comprobantes/comprobantes.csv",
        "Los comprobantes subidos: tipo, tamaño, fecha y quién los subió. Su contenido está en la carpeta \
         comprobantes.",
    ),
    (
        "totales_de_lo_borrado/pedidos.csv",
        "Los pedidos ya borrados (con más de 3 meses), contados por día, tienda, estado, transportadora y ciudad, \
         sin datos de los clientes: con ellos el tablero da los mismos números. En todos estos totales, fuente_id es \
         la tienda; va vacío en lo borrado antes del 17/12/2026, que solo cuenta en «Todas las tiendas».",
    ),
    (
        "totales_de_lo_borrado/productos.csv",
        "Las unidades de cada producto en los pedidos ya borrados, por día y tienda.",
    ),
    (
        "totales_de_lo_borrado/resultados.csv",
        "El resultado de las gestiones de los pedidos ya borrados, por día, tienda y persona.",
    ),
    (
        "totales_de_lo_borrado/sin_marcar.csv",
        "Las salidas de pendiente de los pedidos ya borrados que nadie marcó, por día y tienda.",
    ),
    (
        "totales_de_lo_borrado/cancelaciones.csv",
        "Las cancelaciones de los pedidos ya borrados, por día, tienda y motivo.",
    ),
    (
        "totales_de_lo_borrado/cancelaciones_por_producto.csv",
        "Las cancelaciones de los pedidos ya borrados, por día, tienda, motivo y producto.",
    ),
    (
        "totales_de_lo_borrado/pedidos_con_novedad.csv",
        "Los pedidos ya borrados que pasaron por novedad, por día, tienda, transportadora, cómo terminaron, si se \
         solucionó su última novedad y si el equipo los gestionó.",
    ),
    (
        "costos_del_mes.csv",
        "Los costos administrativos y de publicidad que escribió el administrador, por tienda y mes, en la unidad menor \
         de su moneda.",
    ),
    (
        "totales_de_lo_borrado/logistica.csv",
        "La logística de los pedidos ya borrados que se confirmaron: por día, tienda, moneda, producto principal, \
         transportadora, departamento, ciudad y cómo terminaron, con el recaudo, los fletes, las ganancias y los tiempos.",
    ),
    (
        "totales_de_lo_borrado/motivos_de_novedad.csv",
        "Lo mismo, por motivo de novedad (un pedido con novedades de dos motivos cuenta en los dos).",
    ),
    (
        "totales_de_lo_borrado/efectividad.csv",
        "Cómo terminaron los pedidos ya borrados que salieron confirmados, por día, tienda y persona (la efectividad \
         real).",
    ),
    (
        "auditoria/auditoria.csv",
        "El registro de auditoría: quién hizo qué y cuándo, desde qué IP.",
    ),
];

/// La descripción de un archivo del ZIP.
pub fn descripcion(nombre: &str) -> Option<&'static str> {
    DESCRIPCIONES
        .iter()
        .find(|(archivo, _)| *archivo == nombre)
        .map(|(_, descripcion)| *descripcion)
}

/// `1 fila`, `2 filas`.
fn filas(n: u64) -> String {
    if n == 1 {
        "1 fila".into()
    } else {
        format!("{n} filas")
    }
}

/// Lo que explica el ZIP a quien lo abre: qué es cada archivo y cómo leerlo. Con `\r\n`, para el Bloc de notas.
fn leeme(
    nombre: &str,
    (tomada, zona_de_la_empresa): (DateTime, &str),
    zona: &str,
    csv: &[(String, u64)],
    resumen: &Resumen,
) -> String {
    let mut t = String::new();
    // Escribir en un String no falla.
    let _ = writeln!(t, "DATOS DE {} EN LOGISTICA NOTIASIS", nombre.to_uppercase());
    let _ = writeln!(
        t,
        "Exportados el {} a las {:02}:{:02} (hora de {zona_de_la_empresa}).",
        tomada.date(),
        tomada.hour(),
        tomada.minute()
    );
    let _ = writeln!(t);
    let _ = writeln!(
        t,
        "Este ZIP tiene los datos que la empresa guarda en la plataforma, todos del mismo momento: un archivo CSV por \
         tabla, los comprobantes de los anticipos y este LEEME."
    );
    let _ = writeln!(t);
    let _ = writeln!(t, "CÓMO LEERLOS");
    for linea in [
        "- Los CSV se abren con Excel, LibreOffice Calc o Google Sheets: van en UTF-8 (con BOM), con «;» entre \
         columnas y cada valor entre comillas.",
        "- Una celda vacía y sin comillas es un dato que no existe; \"\" es un texto vacío.",
        "- Un texto que empieza por = + - o @ lleva un apóstrofo (') delante, para que la hoja de cálculo no lo tome \
         por una fórmula.",
        "- Los valores van sin decimales, en la unidad menor de su moneda: los pesos colombianos tal cual (59900 es \
         $ 59.900) y las demás monedas en centavos (15000 es Q 150,00). La moneda de cada pedido está en \
         pedidos/pedidos.csv.",
    ] {
        let _ = writeln!(t, "{linea}");
    }
    let _ = writeln!(
        t,
        "- Las fechas con hora van en la hora de {zona}, con su diferencia con UTC al final (-05 es cinco horas \
         menos que UTC)."
    );
    for linea in [
        "- Una columna terminada en _id señala la fila con ese id en otro archivo: pedido_id en pedidos/pedidos.csv, \
         cliente_id en clientes/clientes.csv, producto_id en productos/productos.csv. usuario_id y las columnas \
         terminadas en _por (creado_por, actualizado_por…) señalan a una persona de empresa/miembros.csv.",
        "- Los textos con un valor fijo (estados, roles, tipos) van con su nombre interno, p. ej. por_despachar.",
    ] {
        let _ = writeln!(t, "{linea}");
    }
    let _ = writeln!(t);
    let _ = writeln!(t, "LOS ARCHIVOS");
    for (archivo, n) in csv {
        let _ = writeln!(
            t,
            "{archivo} ({}): {}",
            filas(*n),
            descripcion(archivo).unwrap_or("Una tabla de la empresa.")
        );
    }
    let _ = writeln!(
        t,
        "comprobantes/<id>.<extensión> ({}): los comprobantes de los anticipos tal como se subieron; <id> es el de \
         comprobantes/comprobantes.csv.",
        if resumen.comprobantes == 1 {
            "1 archivo".to_owned()
        } else {
            format!("{} archivos", resumen.comprobantes)
        }
    );
    if !resumen.sin_contenido.is_empty() {
        let ids: Vec<String> = resumen.sin_contenido.iter().map(i64::to_string).collect();
        let _ = writeln!(
            t,
            "  Estos no estaban en el servidor y no van en el ZIP: {}.",
            ids.join(", ")
        );
    }
    let _ = writeln!(t);
    let _ = writeln!(t, "LO QUE NO VA");
    for linea in [
        "- Las contraseñas, los tokens de Dropi y los enlaces de las invitaciones: son secretos y no sirven fuera de \
         la plataforma.",
        "- Los pedidos con más de 3 meses: se borran cada mes, como dice la política de datos. Sus totales, sin datos \
         de los clientes, están en totales_de_lo_borrado.",
        "- Los avisos de la campana de cada persona (se borran solos) y los registros técnicos de las \
         sincronizaciones con Dropi y de las tareas internas.",
    ] {
        let _ = writeln!(t, "{linea}");
    }
    t.replace('\n', "\r\n")
}

fn solo_propietario() -> ErrorHttp {
    ErrorHttp::nuevo(
        StatusCode::FORBIDDEN,
        "solo_propietario",
        "Solo el propietario de la empresa puede exportar sus datos.",
    )
}

/// Exportar todos los datos de la empresa en un ZIP (EMP-19, solo el propietario).
#[utoipa::path(get, path = "/api/v1/empresa/exportacion", tag = "empresas",
    responses(
        (status = 200, description = "El ZIP, que se arma mientras se descarga", content_type = "application/zip"),
        (status = 403, description = "No es el propietario (solo_propietario)", content_type = "application/problem+json"),
        (status = 429, description = "Ya hay otras exportaciones en curso (exportacion_en_curso)", content_type = "application/problem+json")))]
pub(crate) async fn exportar_empresa(
    State(exportaciones): State<Exportaciones>,
    ConEmpresa(actor): ConEmpresa,
    acceso: ContextoDeAcceso,
) -> Result<Response, ErrorHttp> {
    if !actor.es_propietario {
        return Err(solo_propietario());
    }
    let permiso = Arc::clone(&exportaciones.en_curso)
        .try_acquire_owned()
        .map_err(|_| {
            ErrorHttp::nuevo(
                StatusCode::TOO_MANY_REQUESTS,
                "exportacion_en_curso",
                "Se están preparando otras exportaciones. Intenta de nuevo en unos minutos.",
            )
        })?;
    let solicitante = Solicitante::Propietario {
        usuario: actor.usuario,
        ip: acceso.ip,
    };
    let exportacion = preparar(&exportaciones.pool, actor.empresa, solicitante)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, "no se pudo preparar la exportación de la empresa");
            ErrorHttp::interno()
        })?;
    let nombre = exportacion.nombre_del_zip();
    let empresa = actor.empresa.valor();

    let (tx, rx) = mpsc::channel::<Result<Vec<u8>, io::Error>>(2);
    let carpeta = exportaciones.carpeta.clone();
    let runtime = Handle::current();
    tokio::task::spawn_blocking(move || {
        let _permiso = permiso;
        let resultado = escribir_zip(exportacion, &carpeta, &runtime, |parte| {
            tx.blocking_send(Ok(parte)).is_ok()
        });
        match resultado {
            Ok(resumen) => tracing::info!(
                empresa,
                archivos = resumen.csv,
                filas = resumen.filas,
                comprobantes = resumen.comprobantes,
                sin_contenido = resumen.sin_contenido.len(),
                bytes = resumen.bytes,
                "exportación de la empresa descargada"
            ),
            Err(ErrorZip::Cortado) => {
                tracing::info!(empresa, "la exportación de la empresa se dejó de descargar");
            }
            Err(error) => {
                tracing::error!(empresa, error = %error, "no se pudo terminar la exportación de la empresa");
                // Corta la descarga: el navegador la muestra fallida en lugar de guardar un ZIP roto.
                let _ = tx.blocking_send(Err(io::Error::other(error.to_string())));
            }
        }
    });
    let partes =
        futures_util::stream::unfold(
            rx,
            |mut rx| async move { rx.recv().await.map(|parte| (parte, rx)) },
        );
    Ok((
        [
            (header::CONTENT_TYPE, "application/zip".to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{nombre}\""),
            ),
            (header::CACHE_CONTROL, "no-store".to_owned()),
        ],
        Body::from_stream(partes),
    )
        .into_response())
}

#[derive(Debug, PartialEq, Eq)]
struct Opciones {
    empresa: i64,
    archivo: PathBuf,
}

impl Opciones {
    fn leer(argumentos: &[String]) -> Option<Self> {
        let (mut empresa, mut archivo) = (None, None);
        let mut resto = argumentos.iter();
        while let Some(argumento) = resto.next() {
            match argumento.as_str() {
                "--empresa" => empresa = Some(resto.next()?.parse::<i64>().ok().filter(|n| *n > 0)?),
                "--archivo" => archivo = Some(PathBuf::from(resto.next().filter(|a| !a.is_empty())?)),
                _ => return None,
            }
        }
        Some(Self {
            empresa: empresa?,
            archivo: archivo?,
        })
    }
}

/// Escribe el ZIP en un archivo nuevo (no pisa uno que exista); si algo falla, lo borra.
fn guardar(
    exportacion: Exportacion,
    carpeta: &Path,
    ruta: &Path,
    runtime: &Handle,
) -> Result<Resumen, String> {
    let archivo = std::fs::File::create_new(ruta).map_err(|error| {
        if error.kind() == io::ErrorKind::AlreadyExists {
            format!("Ya existe {}: elija otro nombre (no se pisa).", ruta.display())
        } else {
            format!("No se pudo crear {}: {error}", ruta.display())
        }
    })?;
    let mut salida = io::BufWriter::new(archivo);
    let mut fallo = None;
    let resultado = escribir_zip(exportacion, carpeta, runtime, |parte| {
        match salida.write_all(&parte) {
            Ok(()) => true,
            Err(error) => {
                fallo = Some(error);
                false
            }
        }
    });
    let resultado = match resultado {
        Ok(resumen) => salida
            .into_inner()
            .map_err(|error| error.into_error())
            .and_then(|archivo| archivo.sync_all())
            .map(|()| resumen)
            .map_err(|error| format!("No se pudo escribir {}: {error}", ruta.display())),
        Err(ErrorZip::Cortado) => Err(format!(
            "No se pudo escribir {}: {}",
            ruta.display(),
            fallo.map_or_else(|| "sin detalle".to_owned(), |e| e.to_string())
        )),
        Err(error) => Err(error.to_string()),
    };
    if resultado.is_err() {
        let _ = std::fs::remove_file(ruta);
    }
    resultado
}

/// `notiasis exportar-empresa --empresa <id> --archivo <ruta.zip>`.
pub(crate) async fn ejecutar(argumentos: &[String]) -> ExitCode {
    let Some(opciones) = Opciones::leer(argumentos) else {
        eprintln!("{USO}");
        return ExitCode::from(SALIDA_USO);
    };
    let carpeta: PathBuf = leer_entorno("NOTIASIS_DIRECTORIO_ARCHIVOS")
        .unwrap_or_else(|| DIRECTORIO_ARCHIVOS_POR_DEFECTO.into())
        .into();
    if !carpeta.is_dir() {
        eprintln!(
            "No está la carpeta de los comprobantes ({}). Corra el comando en el contenedor de la API.",
            carpeta.display()
        );
        return ExitCode::FAILURE;
    }
    let pool = match consola::conectar().await {
        Ok(pool) => pool,
        Err(salida) => return salida,
    };
    let empresa = IdEmpresa::nuevo(opciones.empresa);
    let preparada = preparar(&pool, empresa, Solicitante::Consola).await;
    pool.close().await;
    let exportacion = match preparada {
        Ok(exportacion) => exportacion,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    let nombre = exportacion.nombre.clone();
    let ruta = opciones.archivo.clone();
    let runtime = Handle::current();
    let guardado = tokio::task::spawn_blocking(move || guardar(exportacion, &carpeta, &ruta, &runtime)).await;
    match guardado {
        Ok(Ok(resumen)) => {
            consola::imprimir(&format!(
                "{nombre} (empresa {}): {} archivos CSV con {} filas y {} comprobantes en {} ({} bytes).",
                opciones.empresa,
                resumen.csv,
                resumen.filas,
                resumen.comprobantes,
                opciones.archivo.display(),
                resumen.bytes
            ));
            if !resumen.sin_contenido.is_empty() {
                consola::imprimir(&format!(
                    "{} comprobantes no estaban en la carpeta (el LEEME del ZIP dice cuáles).",
                    resumen.sin_contenido.len()
                ));
            }
            ExitCode::SUCCESS
        }
        Ok(Err(error)) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("La exportación se detuvo: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn argumentos(texto: &str) -> Vec<String> {
        texto.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn las_opciones_de_la_linea_de_comandos() {
        assert_eq!(
            Opciones::leer(&argumentos("--empresa 3 --archivo /tmp/e.zip")),
            Some(Opciones {
                empresa: 3,
                archivo: "/tmp/e.zip".into()
            })
        );
        assert_eq!(
            Opciones::leer(&argumentos("--archivo e.zip --empresa 7")),
            Some(Opciones {
                empresa: 7,
                archivo: "e.zip".into()
            })
        );
        for mal in [
            "",
            "--empresa 3",
            "--archivo e.zip",
            "--empresa 0 --archivo e.zip",
            "--empresa tres --archivo e.zip",
            "--empresa 3 --archivo",
            "--empresa 3 --archivo e.zip --simulacro",
        ] {
            assert_eq!(Opciones::leer(&argumentos(mal)), None, "{mal}");
        }
    }

    #[test]
    fn el_nombre_del_zip_lleva_la_empresa_sin_tildes_ni_espacios() {
        assert_eq!(para_archivo("Logística Notiasis"), "logistica-notiasis");
        assert_eq!(para_archivo("  Peña & Hijos S.A.S. "), "pena-hijos-s-a-s");
        assert_eq!(para_archivo("¿?"), "empresa");
        assert_eq!(para_archivo(&"a".repeat(80)).len(), 40);
    }

    #[test]
    fn cada_archivo_tiene_una_descripcion_sola() {
        let mut nombres: Vec<&str> = DESCRIPCIONES.iter().map(|(nombre, _)| *nombre).collect();
        nombres.sort_unstable();
        let antes = nombres.len();
        nombres.dedup();
        assert_eq!(nombres.len(), antes, "hay una descripción repetida");
        assert_eq!(
            descripcion("pedidos/pedidos.csv").map(|d| d.starts_with("Los pedidos")),
            Some(true)
        );
        assert_eq!(descripcion("otro.csv"), None);
    }
}
