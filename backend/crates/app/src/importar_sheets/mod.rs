//! OPS-01 · `notiasis importar-sheets`: pasa el Google Sheets del sistema anterior (una copia `.xlsx` y, aparte, el
//! `CONFIG` de las propiedades del script) a una empresa de la plataforma. Todo o nada, en una sola transacción;
//! con `--simulacro` hace todo y lo revierte, para revisar el informe antes. Se puede repetir: lo que ya se importó
//! no se duplica (la importación final del día D solo trae lo nuevo).
//!
//! Antes, la empresa debe tener conectada su cuenta de Dropi y el historial ya traído: los pedidos vuelven a venir
//! de Dropi, y del Sheets solo se toma lo que la plataforma no puede saber (el equipo, quién gestionó qué, la
//! bitácora, los cortes y la configuración). Guía: `docs/importar-sheets.md`.
//!
//! - [`libro`]: lee las pestañas del `.xlsx` como texto, como el Apps Script.
//! - [`legado`]: qué significa cada fila (las reglas del Apps Script).
//! - [`escritura`]: lo que se guarda, paso por paso.
//! - [`informe`]: lo que se leyó, se importó, ya estaba o se omitió (sin datos de clientes).

mod escritura;
mod informe;
mod legado;
mod libro;

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::process::ExitCode;

use identidad::ModuloIdentidad;
use nucleo::{Alcance, IdEmpresa};
use plataforma::base_datos::UnidadDeTrabajo;
use sqlx::PgPool;

pub use informe::{Conteo, Informe, Pestana};
pub use legado::ConfigLegada;
pub use libro::Libro;

use crate::{SALIDA_USO, consola};
use escritura::bd;
use legado::{CambioLegado, GestionLegada, NotaLegada};

const USO: &str = "Uso: notiasis importar-sheets --empresa <id> --archivo <copia.xlsx> [--config <config.json>] [--simulacro]";

/// Importa el libro (y el `CONFIG`, si se tiene) a la empresa. Con `simulacro`, revierte todo al final.
pub async fn importar(
    pool: &PgPool,
    empresa: i64,
    libro: &Libro,
    config: Option<&ConfigLegada>,
    simulacro: bool,
) -> Result<Informe, String> {
    let mut informe = Informe {
        simulacro,
        ..Informe::default()
    };
    let usuarios = legado::usuarios(libro, &mut informe);
    let estados = legado::estados(libro, &mut informe);
    let gestiones = legado::gestiones(libro, &mut informe);
    let notas = legado::notas(libro, &mut informe);
    let cambios = legado::cambios(libro, &mut informe);
    let cortes = legado::cortes(libro, &mut informe);
    let productos = legado::productos(libro, &mut informe);
    let recomendaciones = legado::recomendaciones(libro, &mut informe);
    let oficinas = legado::oficinas(libro, &mut informe);
    let por_dia = legado::pedidos_por_dia(libro);

    let cuentas = ModuloIdentidad::nuevo(pool.clone()).cuentas();
    let alcance = Alcance::Sistema {
        empresa: IdEmpresa::nuevo(empresa),
    };
    let mut c = UnidadDeTrabajo::iniciar(pool, alcance).await.map_err(bd)?;
    let (nombre, d) = escritura::destino(&mut c, empresa).await?;
    informe.empresa = nombre;
    if let Some(config) = config {
        escritura::configuracion(&mut c, &d, config, &mut informe).await?;
    }
    let alias = escritura::usuarios(&mut c, cuentas.as_ref(), &d, &usuarios, &mut informe).await?;
    escritura::estados(&mut c, &d, &estados, &mut informe).await?;

    let mut numeros: Vec<i64> = gestiones
        .iter()
        .map(|g| g.pedido)
        .chain(notas.iter().map(|n| n.pedido))
        .chain(cambios.iter().map(|x| x.pedido))
        .collect();
    numeros.sort_unstable();
    numeros.dedup();
    let pedidos = escritura::pedidos(&mut c, &d, &numeros).await?;
    informe.pedidos_ausentes = ausentes(&gestiones, &notas, &cambios, &pedidos);

    // Solo las personas con algo que importar: las de gestiones y notas de pedidos que están, y las de los cortes.
    let nombres: BTreeSet<String> = gestiones
        .iter()
        .filter(|g| pedidos.contains_key(&g.pedido))
        .map(|g| g.persona.clone())
        .chain(
            notas
                .iter()
                .filter(|n| pedidos.contains_key(&n.pedido))
                .map(|n| n.persona.clone()),
        )
        .chain(
            cortes
                .iter()
                .flat_map(|k| k.filas.iter().filter_map(|f| f.persona.clone())),
        )
        .collect();
    let personas = escritura::personas(&mut c, cuentas.as_ref(), &d, &nombres, &alias, &mut informe).await?;

    escritura::gestiones(&mut c, &d, &gestiones, &pedidos, &personas, &mut informe).await?;
    escritura::notas(&mut c, &d, &notas, &pedidos, &personas, &mut informe).await?;
    escritura::cambios(&mut c, &d, &cambios, &pedidos, &personas, &mut informe).await?;
    escritura::cortes(&mut c, &d, &cortes, &personas, &mut informe).await?;
    escritura::productos(&mut c, &d, &productos, &mut informe).await?;
    if let Some(config) = config {
        escritura::plantillas(&mut c, &d, config, &mut informe).await?;
    }
    escritura::recomendaciones(&mut c, &d, &recomendaciones, &mut informe).await?;
    escritura::oficinas(&mut c, &d, &oficinas, &mut informe).await?;
    escritura::comparar_pedidos(&mut c, &d, &por_dia, &mut informe).await?;

    // Las verificaciones diferidas (una nota necesita texto o etiquetas) corren ya: así el simulacro falla donde
    // fallaría la importación de verdad.
    sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
        .execute(c.conexion())
        .await
        .map_err(bd)?;
    if simulacro {
        c.revertir().await.map_err(bd)?;
    } else {
        escritura::auditar(&mut c, &d, &informe).await?;
        c.confirmar().await.map_err(bd)?;
    }
    Ok(informe)
}

/// Cuántos pedidos del historial no están en la plataforma, y de qué días son sus filas.
fn ausentes(
    gestiones: &[GestionLegada],
    notas: &[NotaLegada],
    cambios: &[CambioLegado],
    pedidos: &HashMap<i64, i64>,
) -> Option<(usize, String, String)> {
    let mut numeros = BTreeSet::new();
    let mut fechas = BTreeSet::new();
    let filas = gestiones
        .iter()
        .map(|g| (g.pedido, &g.fecha))
        .chain(notas.iter().map(|n| (n.pedido, &n.fecha)))
        .chain(cambios.iter().map(|x| (x.pedido, &x.fecha)));
    for (pedido, fecha) in filas {
        if !pedidos.contains_key(&pedido) {
            numeros.insert(pedido);
            fechas.insert(fecha);
        }
    }
    Some((
        numeros.len(),
        (*fechas.first()?).clone(),
        (*fechas.last()?).clone(),
    ))
}

#[derive(Debug, PartialEq, Eq)]
struct Opciones {
    empresa: i64,
    archivo: PathBuf,
    config: Option<PathBuf>,
    simulacro: bool,
}

impl Opciones {
    fn leer(argumentos: &[String]) -> Option<Self> {
        let (mut empresa, mut archivo, mut config, mut simulacro) = (None, None, None, false);
        let mut resto = argumentos.iter();
        while let Some(argumento) = resto.next() {
            match argumento.as_str() {
                "--empresa" => empresa = Some(resto.next()?.parse::<i64>().ok().filter(|n| *n > 0)?),
                "--archivo" => archivo = Some(PathBuf::from(resto.next()?)),
                "--config" => config = Some(PathBuf::from(resto.next()?)),
                "--simulacro" => simulacro = true,
                _ => return None,
            }
        }
        Some(Self {
            empresa: empresa?,
            archivo: archivo?,
            config,
            simulacro,
        })
    }
}

/// `notiasis importar-sheets --empresa <id> --archivo <copia.xlsx> [--config <config.json>] [--simulacro]`.
pub(crate) async fn ejecutar(argumentos: &[String]) -> ExitCode {
    let Some(opciones) = Opciones::leer(argumentos) else {
        eprintln!("{USO}");
        return ExitCode::from(SALIDA_USO);
    };
    let libro = match Libro::abrir(&opciones.archivo) {
        Ok(libro) => libro,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    let config = match &opciones.config {
        None => None,
        Some(ruta) => {
            let leido = std::fs::read_to_string(ruta)
                .map_err(|e| format!("No se pudo leer {}: {e}", ruta.display()))
                .and_then(|texto| ConfigLegada::desde_json(&texto));
            match leido {
                Ok(config) => Some(config),
                Err(error) => {
                    eprintln!("{error}");
                    return ExitCode::FAILURE;
                }
            }
        }
    };
    let pool = match consola::conectar().await {
        Ok(pool) => pool,
        Err(salida) => return salida,
    };
    let resultado = importar(
        &pool,
        opciones.empresa,
        &libro,
        config.as_ref(),
        opciones.simulacro,
    )
    .await;
    pool.close().await;
    match resultado {
        Ok(informe) => {
            consola::imprimir(&informe.to_string());
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("No se importó nada. {error}");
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
            Opciones::leer(&argumentos("--empresa 3 --archivo copia.xlsx --simulacro")),
            Some(Opciones {
                empresa: 3,
                archivo: "copia.xlsx".into(),
                config: None,
                simulacro: true
            })
        );
        assert_eq!(
            Opciones::leer(&argumentos("--config c.json --archivo a.xlsx --empresa 1")).map(|o| o.config),
            Some(Some("c.json".into()))
        );
        for mal in [
            "--archivo a.xlsx",
            "--empresa 1",
            "--empresa cero --archivo a.xlsx",
            "--empresa 1 --archivo",
            "--empresa 1 --archivo a.xlsx --otra",
        ] {
            assert_eq!(Opciones::leer(&argumentos(mal)), None, "{mal}");
        }
    }
}
