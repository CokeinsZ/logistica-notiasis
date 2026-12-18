//! `notiasis borrar-pedidos-viejos [--empresa <id>] [--simulacro]`: la retención de 3 meses que prometen la política de
//! datos y el contrato de transmisión (docs/politica-de-datos.md). Guía: docs/borrado-mensual.md.
//!
//! En cada empresa, en una sola transacción, borra los pedidos con más de 3 meses (creados antes de hoy menos 3
//! meses, en la zona de la empresa) con sus líneas, su historial, sus gestiones, notas y anticipos, los comprobantes
//! de esos anticipos y los clientes que se quedan sin pedidos. Antes guarda los totales para los reportes, sin datos
//! personales, y verifica que el tablero y el desempeño (de toda la empresa y de cada tienda) den lo mismo antes y
//! después; si no, no borra nada. La sincronización ya no vuelve a traer pedidos de esos días. Los usos de las
//! oficinas y sus propuestas (ENV-09) se vuelven a contar con los pedidos que quedan. Con `--simulacro` hace todo y lo
//! revierte.
//!
//! Cada módulo borra lo suyo por su API; este comando solo los pone en orden. Lo de una empresa que falla no frena a
//! las demás. Corre en el contenedor de la API: es el que tiene la carpeta de los comprobantes.

use std::fmt;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use auditoria::api::{Auditar, AuditoriaPg, EntradaAuditoria};
use gestion::api::GestionBorrada;
use jiff::civil::Date;
use jiff::{Timestamp, ToSpan};
use nucleo::{Alcance, IdEmpresa};
use plataforma::base_datos::UnidadDeTrabajo;
use plataforma::configuracion::{DIRECTORIO_ARCHIVOS_POR_DEFECTO, leer_entorno};
use reportes::api::TotalesGuardados;
use serde_json::json;
use sqlx::PgPool;

use crate::reacciones::DireccionesDePedidosApp;
use crate::{SALIDA_USO, consola};

const USO: &str = "Uso: notiasis borrar-pedidos-viejos [--empresa <id>] [--simulacro]";

/// Cuántos meses se guardan los pedidos (la política de datos).
pub const MESES_DE_RETENCION: i8 = 3;

/// El último día de creación que se borra hoy: los pedidos con más de 3 meses son los creados antes de hoy menos 3
/// meses (el 10 de febrero se borra hasta el 9 de noviembre).
pub fn ultimo_dia_a_borrar(hoy: Date) -> Date {
    let limite = hoy.saturating_sub(MESES_DE_RETENCION.months());
    limite.yesterday().unwrap_or(limite)
}

/// Lo que se borró (o se borraría, en el simulacro) en una empresa. Sin datos personales: solo cuentas y fechas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Borrado {
    pub empresa: IdEmpresa,
    pub nombre: String,
    /// Los pedidos creados hasta este día (incluido).
    pub hasta: Date,
    /// El día de creación del pedido más viejo que se borró.
    pub desde: Option<Date>,
    pub pedidos: usize,
    pub retirados: u32,
    pub en_curso: u32,
    pub totales: TotalesGuardados,
    pub gestion: GestionBorrada,
    pub clientes: u64,
    /// Los comprobantes que se borraron de la base.
    pub comprobantes: usize,
    /// Cuántos de ellos ya no tenían su contenido en el disco.
    pub faltan_en_disco: usize,
    /// Cuántos se borraron del disco y lo que no se pudo (vacío en el simulacro).
    pub del_disco: u32,
    pub errores_del_disco: Vec<String>,
    pub simulacro: bool,
}

impl fmt::Display for Borrado {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "{} (empresa {}): pedidos creados hasta el {}",
            self.nombre,
            self.empresa.valor(),
            self.hasta
        )?;
        if self.pedidos == 0 && self.comprobantes == 0 {
            return writeln!(f, "  Nada que borrar.");
        }
        let desde = self.desde.map(|d| format!(", desde el {d}")).unwrap_or_default();
        writeln!(
            f,
            "  Pedidos: {}{desde} ({} retirados en Dropi; {} no habían terminado)",
            self.pedidos, self.retirados, self.en_curso
        )?;
        writeln!(
            f,
            "  Totales guardados para el tablero y el desempeño: {} pedidos de {} días. Los reportes dan lo mismo.",
            self.totales.pedidos, self.totales.dias
        )?;
        writeln!(
            f,
            "  Clientes: {} (los que tienen pedidos más nuevos se quedan)",
            self.clientes
        )?;
        writeln!(
            f,
            "  Gestiones: {} · notas: {} · anticipos: {} · comprobantes: {}",
            self.gestion.gestiones, self.gestion.notas, self.gestion.anticipos, self.comprobantes
        )?;
        if self.faltan_en_disco > 0 {
            writeln!(
                f,
                "  {} de esos comprobantes ya no estaban en el disco.",
                self.faltan_en_disco
            )?;
        }
        if !self.simulacro && self.comprobantes > 0 {
            writeln!(f, "  Comprobantes borrados del disco: {}", self.del_disco)?;
        }
        for error in &self.errores_del_disco {
            writeln!(f, "  ¡No se pudo borrar del disco! {error}")?;
        }
        Ok(())
    }
}

fn bd(error: impl fmt::Display) -> String {
    format!("Error de la base de datos: {error}")
}

/// Las huellas de los reportes: la de toda la empresa y la de cada tienda (cada fuente de pedidos).
async fn huellas(
    c: &mut UnidadDeTrabajo,
    empresa: IdEmpresa,
    tiendas: &[i64],
) -> Result<Vec<reportes::api::Huella>, String> {
    let mut huellas = vec![reportes::api::huella(c, empresa, None).await.map_err(bd)?];
    for tienda in tiendas {
        huellas.push(
            reportes::api::huella(c, empresa, Some(*tienda))
                .await
                .map_err(bd)?,
        );
    }
    Ok(huellas)
}

/// Borra los pedidos de la empresa creados hasta `hasta` y lo que depende de ellos (ver el módulo). `carpeta`: la de
/// los comprobantes. Con `simulacro`, revierte todo y no toca el disco. Si algo falla, no se borra nada.
pub async fn borrar_empresa(
    pool: &PgPool,
    empresa: IdEmpresa,
    hasta: Date,
    carpeta: &Path,
    simulacro: bool,
) -> Result<Borrado, String> {
    let mut c = UnidadDeTrabajo::iniciar(pool, Alcance::Sistema { empresa })
        .await
        .map_err(bd)?;
    let nombre = empresas::api::nombre(&mut c, empresa).await.map_err(bd)?;
    let zona = configuracion::api::zona_horaria(&mut c, empresa)
        .await
        .map_err(bd)?;
    // Primero el candado: la sincronización de la empresa espera hasta el final.
    let para_borrar = pedidos::api::para_borrar(&mut c, empresa, hasta)
        .await
        .map_err(bd)?;
    let tiendas: Vec<i64> = pedidos::api::fuentes(&mut c, empresa)
        .await
        .map_err(bd)?
        .into_iter()
        .map(|f| f.id)
        .collect();
    let antes = huellas(&mut c, empresa, &tiendas).await?;

    let ids = &para_borrar.ids;
    let totales = reportes::api::guardar_totales(&mut c, empresa, ids)
        .await
        .map_err(bd)?;
    let gestion = gestion::api::borrar_de_pedidos(&mut c, empresa, ids)
        .await
        .map_err(bd)?;
    let sin_pedidos = pedidos::api::borrar(&mut c, empresa, hasta, ids)
        .await
        .map_err(bd)?;
    let clientes = clientes::api::borrar(&mut c, empresa, &sin_pedidos)
        .await
        .map_err(bd)?;
    // Los usos de las oficinas y sus propuestas, con los pedidos que quedan (ENV-09).
    envios::api::revisar_oficinas(&mut c, empresa, &DireccionesDePedidosApp)
        .await
        .map_err(bd)?;
    // Los comprobantes de esos anticipos y los que se subieron hasta ese día y nadie usa.
    let inicio_del_dia_siguiente = hasta
        .tomorrow()
        .map_err(bd)?
        .to_datetime(jiff::civil::Time::midnight());
    let subidos_antes = zona.to_timestamp(inicio_del_dia_siguiente).map_err(bd)?;
    let en_uso = gestion::api::comprobantes_en_uso(&mut c, empresa)
        .await
        .map_err(bd)?;
    let rutas = archivos::api::borrar_viejos(&mut c, empresa, &gestion.comprobantes, subidos_antes, &en_uso)
        .await
        .map_err(bd)?;
    // En otro contenedor la carpeta existe (viene en la imagen), pero sin los comprobantes: la base los borraría y
    // los archivos se quedarían en el volumen de la API.
    let en_disco = archivos::api::cuantos_en_disco(carpeta, &rutas)
        .await
        .map_err(|e| format!("No se pudo revisar la carpeta de los comprobantes: {e}"))?;
    if !rutas.is_empty() && en_disco == 0 {
        c.revertir().await.map_err(bd)?;
        return Err(format!(
            "Ninguno de los {} comprobantes por borrar está en {}: corra el comando en el contenedor de la API (si \
             ya está en él, esos archivos se perdieron: avise a desarrollo). No se borró nada.",
            rutas.len(),
            carpeta.display()
        ));
    }

    let despues = huellas(&mut c, empresa, &tiendas).await?;
    if antes != despues {
        c.revertir().await.map_err(bd)?;
        return Err(
            "Los reportes no darían lo mismo después de borrar (los totales no quedaron bien guardados). \
             No se borró nada: avise a desarrollo."
                .into(),
        );
    }

    let mut borrado = Borrado {
        empresa,
        nombre,
        hasta,
        desde: para_borrar.desde,
        pedidos: ids.len(),
        retirados: para_borrar.retirados,
        en_curso: para_borrar.en_curso,
        totales,
        gestion,
        clientes,
        comprobantes: rutas.len(),
        faltan_en_disco: rutas.len() - en_disco,
        del_disco: 0,
        errores_del_disco: Vec::new(),
        simulacro,
    };
    if simulacro {
        c.revertir().await.map_err(bd)?;
        return Ok(borrado);
    }
    let entrada = EntradaAuditoria::nueva(
        "retencion",
        "pedidos.borrados_por_retencion",
        "empresa",
        empresa.valor(),
    )
    .en_empresa(empresa)
    .despues(json!({
        "hasta": hasta.to_string(),
        "pedidos": borrado.pedidos,
        "retirados": borrado.retirados,
        "en_curso": borrado.en_curso,
        "clientes": borrado.clientes,
        "gestiones": borrado.gestion.gestiones,
        "notas": borrado.gestion.notas,
        "anticipos": borrado.gestion.anticipos,
        "comprobantes": borrado.comprobantes,
    }));
    AuditoriaPg
        .registrar(&mut c, entrada)
        .await
        .map_err(|e| format!("No se pudo registrar en la auditoría: {e}"))?;
    c.confirmar().await.map_err(bd)?;

    // El contenido de los comprobantes, ya sin filas que lo nombren. Si algo falla, se informa: la base ya no lo usa.
    let (del_disco, errores) = archivos::api::borrar_del_disco(carpeta, &rutas).await;
    borrado.del_disco = del_disco;
    borrado.errores_del_disco = errores;
    Ok(borrado)
}

#[derive(Debug, PartialEq, Eq)]
struct Opciones {
    empresa: Option<i64>,
    simulacro: bool,
}

impl Opciones {
    fn leer(argumentos: &[String]) -> Option<Self> {
        let mut opciones = Self {
            empresa: None,
            simulacro: false,
        };
        let mut resto = argumentos.iter();
        while let Some(argumento) = resto.next() {
            match argumento.as_str() {
                "--empresa" => {
                    opciones.empresa = Some(resto.next()?.parse::<i64>().ok().filter(|n| *n > 0)?);
                }
                "--simulacro" => opciones.simulacro = true,
                _ => return None,
            }
        }
        Some(opciones)
    }
}

/// Las empresas a recorrer: la pedida o todas (también las inhabilitadas y cerradas: sus datos también vencen).
async fn empresas_a_recorrer(pool: &PgPool, una: Option<i64>) -> Result<Vec<IdEmpresa>, String> {
    if let Some(id) = una {
        return Ok(vec![IdEmpresa::nuevo(id)]);
    }
    let mut c = UnidadDeTrabajo::iniciar(pool, Alcance::Plataforma)
        .await
        .map_err(bd)?;
    let todas = empresas::api::resumen(&mut c).await.map_err(bd)?;
    c.confirmar().await.map_err(bd)?;
    Ok(todas.into_iter().map(|e| e.id).collect())
}

/// El último día que se borra en la empresa, según su «hoy».
async fn hasta_en(pool: &PgPool, empresa: IdEmpresa) -> Result<Date, String> {
    let mut c = UnidadDeTrabajo::iniciar(pool, Alcance::Sistema { empresa })
        .await
        .map_err(bd)?;
    let zona = configuracion::api::zona_horaria(&mut c, empresa)
        .await
        .map_err(bd)?;
    c.confirmar().await.map_err(bd)?;
    Ok(ultimo_dia_a_borrar(zona.to_datetime(Timestamp::now()).date()))
}

/// `notiasis borrar-pedidos-viejos [--empresa <id>] [--simulacro]`.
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
    let mut fallas = 0;
    match empresas_a_recorrer(&pool, opciones.empresa).await {
        Err(error) => {
            eprintln!("{error}");
            fallas += 1;
        }
        Ok(empresas) => {
            for empresa in empresas {
                let resultado = match hasta_en(&pool, empresa).await {
                    Ok(hasta) => borrar_empresa(&pool, empresa, hasta, &carpeta, opciones.simulacro).await,
                    Err(error) => Err(error),
                };
                match resultado {
                    Ok(borrado) => {
                        if !borrado.errores_del_disco.is_empty() {
                            fallas += 1;
                        }
                        consola::imprimir(&borrado.to_string());
                    }
                    Err(error) => {
                        fallas += 1;
                        eprintln!("Empresa {}: {error}\n", empresa.valor());
                    }
                }
            }
        }
    }
    pool.close().await;
    if opciones.simulacro {
        consola::imprimir("SIMULACRO: no se borró nada. Sin --simulacro, se borra lo de arriba.");
    }
    if fallas == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[cfg(test)]
mod pruebas {
    use jiff::civil::date;

    use super::*;

    fn argumentos(texto: &str) -> Vec<String> {
        texto.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn las_opciones_de_la_linea_de_comandos() {
        assert_eq!(
            Opciones::leer(&argumentos("")),
            Some(Opciones {
                empresa: None,
                simulacro: false
            })
        );
        assert_eq!(
            Opciones::leer(&argumentos("--simulacro --empresa 3")),
            Some(Opciones {
                empresa: Some(3),
                simulacro: true
            })
        );
        for mal in [
            "--empresa",
            "--empresa cero",
            "--empresa 0",
            "--otra",
            "--meses 2",
        ] {
            assert_eq!(Opciones::leer(&argumentos(mal)), None, "{mal}");
        }
    }

    #[test]
    fn se_borra_lo_creado_antes_de_hoy_menos_tres_meses() {
        assert_eq!(ultimo_dia_a_borrar(date(2027, 2, 10)), date(2026, 11, 9));
        assert_eq!(ultimo_dia_a_borrar(date(2027, 3, 1)), date(2026, 11, 30));
        // Del 31 de mayo, tres meses atrás es el 28 de febrero (no existe el 31).
        assert_eq!(ultimo_dia_a_borrar(date(2027, 5, 31)), date(2027, 2, 27));
    }
}
