//! Lo que significa cada fila del Sheets, con las reglas del Apps Script (`legado/google-sheets.txt`). Las filas que no
//! se pueden leer no se adivinan: se cuentan en el informe con su motivo.

use std::collections::{BTreeMap, HashSet};

use serde::Deserialize;

use super::informe::{Informe, Pestana};
use super::libro::Libro;

/// `CONFIG` de las propiedades del script (no viaja en el .xlsx): se copia aparte como JSON.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigLegada {
    #[serde(default)]
    pub(crate) etiquetas: Vec<String>,
    #[serde(default)]
    pub(crate) plantillas: Vec<PlantillaLegada>,
    pub(crate) cortes_gestion: Option<Vec<String>>,
    pub(crate) cortes_plataforma: Option<Vec<String>>,
    pub(crate) horario_dia: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct PlantillaLegada {
    #[serde(default)]
    pub(crate) nombre: String,
    #[serde(default)]
    pub(crate) producto: String,
    #[serde(default)]
    pub(crate) mensaje: String,
}

impl ConfigLegada {
    pub fn desde_json(texto: &str) -> Result<Self, String> {
        serde_json::from_str(texto).map_err(|e| format!("El CONFIG no es el JSON del sistema anterior: {e}"))
    }
}

/// `aviso\s*N` en el nombre (sin otro dígito después) y si dice «anticipo», como `plantillaAviso` del index.html.
pub(crate) fn uso_de_plantilla(nombre: &str) -> (Option<i16>, Option<bool>) {
    let nombre = nombre.to_lowercase();
    let aviso = [1_i16, 2].into_iter().find(|n| {
        nombre.match_indices("aviso").any(|(i, _)| {
            let resto = nombre[i + 5..].trim_start();
            resto.starts_with(&n.to_string()) && !resto[1..].starts_with(|c: char| c.is_ascii_digit())
        })
    });
    (aviso, nombre.contains("anticipo").then_some(true))
}

pub(crate) struct UsuarioLegado {
    pub(crate) login: String,
    pub(crate) nombre: String,
    pub(crate) rol: &'static str,
    pub(crate) estado: &'static str,
    pub(crate) permisos: Vec<&'static str>,
}

pub(crate) struct EstadoLegado {
    pub(crate) nombre: String,
    pub(crate) grupo: &'static str,
    pub(crate) sugerido: &'static str,
}

pub(crate) struct GestionLegada {
    pub(crate) clave: String,
    pub(crate) pedido: i64,
    pub(crate) persona: String,
    pub(crate) resultado: &'static str,
    pub(crate) fecha: String,
    pub(crate) hora: String,
    pub(crate) programada: Option<String>,
    pub(crate) anticipo: bool,
    pub(crate) nota: Option<String>,
}

pub(crate) struct NotaLegada {
    pub(crate) clave: String,
    pub(crate) pedido: i64,
    pub(crate) persona: String,
    pub(crate) fecha: String,
    pub(crate) hora: String,
    pub(crate) etiquetas: Vec<String>,
    pub(crate) texto: Option<String>,
    pub(crate) estado: Option<String>,
}

pub(crate) struct CambioLegado {
    pub(crate) pedido: i64,
    pub(crate) fecha: String,
    pub(crate) hora: String,
    /// El estado nuevo en Dropi: su grupo en la plataforma dice si se canceló o se confirmó.
    pub(crate) estado: String,
    /// `None`: «Sin marcar».
    pub(crate) persona: Option<String>,
}

/// Un corte: las filas del Sheets con la misma fecha, hora programada, hora real y tipo.
pub(crate) struct CorteLegado {
    pub(crate) tipo: &'static str,
    pub(crate) fecha: String,
    pub(crate) hora_programada: String,
    pub(crate) hora_real: String,
    /// pendientes, verde, amarillo, naranja, rojo, creados del día, confirmados y cancelados de los creados, por
    /// despachar, en camino, en oficina, novedad, entregados y devoluciones del día, confirmados y cancelados del día.
    pub(crate) cifras: [i64; 16],
    pub(crate) filas: Vec<FilaDeCorteLegada>,
    /// Cuántas filas del Sheets reúne (para el informe).
    pub(crate) filas_del_sheets: usize,
}

pub(crate) struct FilaDeCorteLegada {
    /// `persona`, `equipo` o `sin_marcar`.
    pub(crate) fila: &'static str,
    pub(crate) persona: Option<String>,
    /// gestionados del corte y del día, registros del día, confirmados y cancelados del corte y del día.
    pub(crate) cifras: [i64; 7],
    pub(crate) resultados: BTreeMap<&'static str, i64>,
}

pub(crate) const SIN_MARCAR: &str = "Sin marcar";

/// `GRUPOS` del Apps Script → `pedidos.grupo_estado`.
fn grupo(texto: &str) -> Option<&'static str> {
    Some(match texto.trim() {
        "Pendiente confirmación" => "pendiente_confirmacion",
        "Cancelado" => "cancelado",
        "Por despachar" => "por_despachar",
        "En camino" => "en_camino",
        "En oficina" => "en_oficina",
        "Novedad" => "novedad",
        "Entregado" => "entregado",
        "Devolución" => "devolucion",
        "Indemnizado o perdido" => "indemnizado_perdido",
        "Sin estado" => "sin_estado",
        _ => return None,
    })
}

/// `RESULTADOS` del Apps Script → `gestion.resultado`.
fn resultado(texto: &str) -> Option<&'static str> {
    Some(match texto.trim() {
        "Aviso 1" => "aviso_1",
        "Aviso 2" => "aviso_2",
        "Programado" => "programado",
        "Confirmado" => "confirmado",
        "Cancelado" => "cancelado",
        _ => return None,
    })
}

/// `PERMISOS` del Apps Script → `empresas.permiso`.
fn permiso(texto: &str) -> Option<&'static str> {
    Some(match texto.trim() {
        "gestionar_pedidos" => "gestionar_pedidos",
        "editar_envios" => "editar_envios",
        "ver_dropi" => "ver_pedidos",
        "ver_clientes" => "ver_clientes",
        "ver_valores" => "ver_valores",
        "borrar" => "borrar_notas",
        _ => return None,
    })
}

/// `AAAA-MM-DD` al principio del texto (como `String(celda).slice(0, 10)`).
pub(crate) fn fecha(texto: &str) -> Option<String> {
    let fecha = texto.trim().get(..10)?;
    fecha.parse::<jiff::civil::Date>().ok().map(|f| f.to_string())
}

/// `HH:MM` al principio del texto (`8:05` también), como `String(celda).slice(0, 5)`.
pub(crate) fn hora(texto: &str) -> Option<String> {
    let (h, resto) = texto.trim().split_once(':')?;
    let m = resto.get(..2)?;
    let (h, m): (u8, u8) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then(|| format!("{h:02}:{m:02}"))
}

fn pedido(texto: &str) -> Option<i64> {
    texto.trim().parse().ok().filter(|n| *n > 0)
}

fn celda(fila: &[String], i: usize) -> &str {
    fila.get(i).map_or("", |c| c.trim())
}

pub(crate) fn recortar(texto: &str, maximo: usize) -> Option<String> {
    let texto = texto.trim();
    (!texto.is_empty()).then(|| texto.chars().take(maximo).collect())
}

fn numero(texto: &str) -> i64 {
    texto
        .trim()
        .parse::<f64>()
        .map_or(0, |n| n.max(0.0).round() as i64)
}

/// La clave de una gestión o nota del Sheets: el ID corto (8 caracteres de un UUID, puede repetirse) con el pedido,
/// la fecha y la hora.
fn clave(id: &str, pedido: i64, fecha: &str, hora: &str) -> String {
    format!("{id}|{pedido}|{fecha} {hora}")
}

pub(crate) fn usuarios(libro: &Libro, informe: &mut Informe) -> Vec<UsuarioLegado> {
    let Some(filas) = libro.hoja("Usuarios") else {
        return Vec::new();
    };
    let mut vistos = HashSet::new();
    filas
        .iter()
        .filter_map(|f| {
            informe.leida(Pestana::Usuarios);
            let login = celda(f, 0).to_lowercase();
            // Completo: así lo escribía el Apps Script en «Persona». Se recorta al crear la cuenta y el miembro.
            let nombre = celda(f, 1).split_whitespace().collect::<Vec<_>>().join(" ");
            if login.is_empty() || nombre.chars().count() < 2 {
                informe.omitida(Pestana::Usuarios, "sin usuario o sin nombre");
                return None;
            }
            if !vistos.insert(login.clone()) {
                informe.omitida(Pestana::Usuarios, "usuario repetido en la hoja");
                return None;
            }
            let rol = if celda(f, 2) == "Administrador" {
                "administrador"
            } else {
                "confirmador"
            };
            let estado = match celda(f, 3) {
                "Activo" => "activo",
                "Pendiente" => "pendiente",
                _ => "bloqueado",
            };
            let permisos = celda(f, 8).split(',').filter_map(permiso).collect();
            Some(UsuarioLegado {
                login,
                nombre,
                rol,
                estado,
                permisos,
            })
        })
        .collect()
}

pub(crate) fn estados(libro: &Libro, informe: &mut Informe) -> Vec<EstadoLegado> {
    let Some(filas) = libro.hoja("Estados") else {
        return Vec::new();
    };
    filas
        .iter()
        .filter_map(|f| {
            informe.leida(Pestana::Estados);
            let nombre = recortar(celda(f, 0), 120);
            match (nombre, grupo(celda(f, 1))) {
                (Some(nombre), Some(g)) => Some(EstadoLegado {
                    nombre,
                    grupo: g,
                    sugerido: grupo(celda(f, 2)).unwrap_or(g),
                }),
                _ => {
                    informe.omitida(Pestana::Estados, "sin nombre o con un grupo desconocido");
                    None
                }
            }
        })
        .collect()
}

pub(crate) fn gestiones(libro: &Libro, informe: &mut Informe) -> Vec<GestionLegada> {
    let Some(filas) = libro.hoja("Gestiones") else {
        return Vec::new();
    };
    filas
        .iter()
        .filter_map(|f| {
            informe.leida(Pestana::Gestiones);
            if celda(f, 9) == "Sí" {
                informe.omitida(Pestana::Gestiones, "anuladas (deshechas en el sistema anterior)");
                return None;
            }
            let (Some(fecha), Some(hora), Some(pedido)) =
                (fecha(celda(f, 1)), hora(celda(f, 2)), pedido(celda(f, 3)))
            else {
                informe.omitida(Pestana::Gestiones, "sin fecha, hora o pedido legibles");
                return None;
            };
            let id = celda(f, 0);
            let persona = celda(f, 4);
            let Some(resultado) = resultado(celda(f, 5)).filter(|_| !id.is_empty() && !persona.is_empty())
            else {
                informe.omitida(Pestana::Gestiones, "sin ID, persona o resultado");
                return None;
            };
            let programada = match resultado {
                "programado" => match self::fecha(celda(f, 6)).filter(|p| *p > fecha) {
                    Some(p) => Some(p),
                    None => {
                        informe.omitida(Pestana::Gestiones, "programadas sin una fecha posterior");
                        return None;
                    }
                },
                _ => None,
            };
            let final_ = matches!(resultado, "confirmado" | "cancelado");
            Some(GestionLegada {
                clave: clave(id, pedido, &fecha, &hora),
                pedido,
                persona: persona.to_owned(),
                resultado,
                anticipo: !final_ && celda(f, 7) == "Sí",
                nota: recortar(celda(f, 8), 1000),
                programada,
                fecha,
                hora,
            })
        })
        .collect()
}

/// Las notas de la bitácora, sin las copias de las gestiones (el Apps Script copiaba cada gestión a la bitácora con
/// el mismo ID; en la plataforma la gestión ya se ve en la ficha).
pub(crate) fn notas(libro: &Libro, informe: &mut Informe) -> Vec<NotaLegada> {
    let Some(filas) = libro.hoja("Bitácora") else {
        return Vec::new();
    };
    let copias: HashSet<(&str, &str)> = libro
        .hoja("Gestiones")
        .unwrap_or_default()
        .iter()
        .map(|g| (celda(g, 0), celda(g, 3)))
        .collect();
    filas
        .iter()
        .filter_map(|f| {
            informe.leida(Pestana::Bitacora);
            if copias.contains(&(celda(f, 0), celda(f, 3))) {
                informe.omitida(Pestana::Bitacora, "copias de gestiones (ya van con la gestión)");
                return None;
            }
            let (Some(fecha), Some(hora), Some(pedido)) =
                (fecha(celda(f, 1)), hora(celda(f, 2)), pedido(celda(f, 3)))
            else {
                informe.omitida(Pestana::Bitacora, "sin fecha, hora o pedido legibles");
                return None;
            };
            let etiquetas: Vec<String> = celda(f, 5).split(',').filter_map(|e| recortar(e, 40)).collect();
            let texto = recortar(celda(f, 6), 1000);
            if celda(f, 4).is_empty() || (etiquetas.is_empty() && texto.is_none()) {
                informe.omitida(Pestana::Bitacora, "sin persona, o sin texto ni etiquetas");
                return None;
            }
            Some(NotaLegada {
                clave: clave(celda(f, 0), pedido, &fecha, &hora),
                pedido,
                persona: celda(f, 4).to_owned(),
                etiquetas,
                texto,
                estado: recortar(celda(f, 7), 120),
                fecha,
                hora,
            })
        })
        .collect()
}

pub(crate) fn cambios(libro: &Libro, informe: &mut Informe) -> Vec<CambioLegado> {
    let Some(filas) = libro.hoja("Cambios") else {
        return Vec::new();
    };
    let mut vistos = HashSet::new();
    filas
        .iter()
        .filter_map(|f| {
            informe.leida(Pestana::Cambios);
            let (Some(fecha), Some(hora), Some(pedido), Some(estado)) = (
                fecha(celda(f, 0)),
                hora(celda(f, 1)),
                pedido(celda(f, 2)),
                recortar(celda(f, 4), 120),
            ) else {
                informe.omitida(Pestana::Cambios, "sin fecha, hora, pedido o estado legibles");
                return None;
            };
            if !vistos.insert((pedido, fecha.clone(), hora.clone(), estado.clone())) {
                informe.omitida(Pestana::Cambios, "repetidos en la hoja");
                return None;
            }
            let persona = Some(celda(f, 5)).filter(|p| !p.is_empty() && *p != SIN_MARCAR && *p != "Sin nota");
            Some(CambioLegado {
                pedido,
                persona: persona.map(str::to_owned),
                estado,
                fecha,
                hora,
            })
        })
        .collect()
}

pub(crate) fn cortes(libro: &Libro, informe: &mut Informe) -> Vec<CorteLegado> {
    let Some(filas) = libro.hoja("Cortes") else {
        return Vec::new();
    };
    let mut cortes: Vec<CorteLegado> = Vec::new();
    for f in filas {
        informe.leida(Pestana::Cortes);
        let tipo = match celda(f, 3) {
            "Gestión" => "gestion",
            "Plataforma" => "plataforma",
            _ => {
                informe.omitida(Pestana::Cortes, "con un tipo desconocido");
                continue;
            }
        };
        let (Some(fecha), Some(real)) = (fecha(celda(f, 0)), hora(celda(f, 2))) else {
            informe.omitida(Pestana::Cortes, "sin fecha u hora legibles");
            continue;
        };
        let Some(programada) = hora(celda(f, 1)) else {
            informe.omitida(Pestana::Cortes, "tomados a mano (no se sabe quién los tomó)");
            continue;
        };
        let n = |i: usize| numero(celda(f, i));
        let cifras = [
            n(5),
            n(6),
            n(7),
            n(8),
            n(9),
            n(14),
            n(15),
            n(16),
            n(17),
            n(18),
            n(19),
            n(20),
            n(21),
            n(22),
            n(25),
            n(26),
        ];
        let persona = celda(f, 4);
        let i = match cortes.iter().position(|c| {
            c.tipo == tipo && c.fecha == fecha && c.hora_programada == programada && c.hora_real == real
        }) {
            Some(i) => i,
            None => {
                cortes.push(CorteLegado {
                    tipo,
                    fecha: fecha.clone(),
                    hora_programada: programada,
                    hora_real: real,
                    cifras,
                    filas: Vec::new(),
                    filas_del_sheets: 0,
                });
                cortes.len() - 1
            }
        };
        let corte = &mut cortes[i];
        if tipo == "plataforma" {
            corte.filas_del_sheets += 1;
            continue;
        }
        // Las cifras de la empresa son las mismas en todas las filas; las del equipo, en la fila «Equipo».
        let (fila, persona) = match persona {
            "Equipo" => {
                corte.cifras = cifras;
                ("equipo", None)
            }
            SIN_MARCAR => ("sin_marcar", None),
            "" => {
                informe.omitida(Pestana::Cortes, "filas sin persona");
                continue;
            }
            p => ("persona", Some(p.to_owned())),
        };
        corte.filas_del_sheets += 1;
        let resultados = celda(f, 13)
            .split('|')
            .filter_map(|parte| {
                let (nombre, cuantos) = parte.split_once(':')?;
                let clave = match nombre.trim() {
                    "Aviso 1" => "aviso_1",
                    "Aviso 2" => "aviso_2",
                    "Programado" => "programado",
                    "Esperando anticipo" => "esperando_anticipo",
                    _ => return None,
                };
                Some((clave, numero(cuantos)))
            })
            .collect();
        corte.filas.push(FilaDeCorteLegada {
            fila,
            persona,
            cifras: [n(10), n(11), n(12), n(23), n(24), n(25), n(26)],
            resultados,
        });
    }
    cortes
}

pub(crate) struct ProductoLegado {
    /// El nombre exacto con el que sale en Dropi.
    pub(crate) nombre: String,
    pub(crate) ids: Vec<i64>,
    /// Precio por 1, 2 y 3 unidades (0: sin precio).
    pub(crate) precios: [i64; 3],
    pub(crate) especificaciones: Option<String>,
    pub(crate) proveedor: Option<String>,
    pub(crate) proveedor_id: Option<String>,
}

/// Los productos como los leía `productosLista_`: los precios son las cifras del texto (`$79.900` → 79900).
pub(crate) fn productos(libro: &Libro, informe: &mut Informe) -> Vec<ProductoLegado> {
    let Some(filas) = libro.hoja("Productos") else {
        return Vec::new();
    };
    let mut vistos = HashSet::new();
    filas
        .iter()
        .filter_map(|f| {
            informe.leida(Pestana::Productos);
            let nombre = celda(f, 0).split_whitespace().collect::<Vec<_>>().join(" ");
            let motivo = match nombre.chars().count() {
                0..2 => Some("sin el nombre exacto de Dropi"),
                201.. => Some("con un nombre de más de 200 caracteres"),
                _ if !vistos.insert(nombre.to_lowercase()) => Some("repetidos en la hoja"),
                _ => None,
            };
            if let Some(motivo) = motivo {
                informe.omitida(Pestana::Productos, motivo);
                return None;
            }
            let ids = celda(f, 1)
                .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
                .filter_map(pedido)
                .collect();
            let precio = |i: usize| {
                celda(f, i)
                    .chars()
                    .filter(char::is_ascii_digit)
                    .collect::<String>()
                    .parse::<i64>()
                    .unwrap_or(0)
            };
            Some(ProductoLegado {
                nombre,
                ids,
                precios: [precio(2), precio(3), precio(4)],
                especificaciones: recortar(celda(f, 5), 5000),
                proveedor: recortar(celda(f, 6), 120).filter(|p| p.chars().count() >= 2),
                proveedor_id: recortar(celda(f, 7), 40),
            })
        })
        .collect()
}

pub(crate) struct RecomendacionLegada {
    pub(crate) ciudad: String,
    pub(crate) transportadora: String,
    /// La segunda de «Envía / Coordinadora».
    pub(crate) alterna: Option<String>,
    pub(crate) nota: Option<String>,
}

pub(crate) fn recomendaciones(libro: &Libro, informe: &mut Informe) -> Vec<RecomendacionLegada> {
    let Some(filas) = libro.hoja("Transportadoras") else {
        return Vec::new();
    };
    filas
        .iter()
        .filter_map(|f| {
            informe.leida(Pestana::Transportadoras);
            let ciudad = recortar(celda(f, 0), 80).filter(|c| c.chars().count() >= 2);
            let mut nombres = celda(f, 1).split('/').filter_map(|t| recortar(t, 80));
            let (Some(ciudad), Some(transportadora)) = (ciudad, nombres.next()) else {
                informe.omitida(Pestana::Transportadoras, "sin ciudad o sin transportadora");
                return None;
            };
            Some(RecomendacionLegada {
                ciudad,
                transportadora,
                alterna: nombres.next(),
                nota: recortar(celda(f, 2), 300),
            })
        })
        .collect()
}

pub(crate) struct OficinaLegada {
    pub(crate) departamento: String,
    pub(crate) ciudad: String,
    pub(crate) direccion: String,
    pub(crate) transportadora: Option<String>,
    pub(crate) nota: Option<String>,
}

/// Diez cifras seguidas, aunque vayan separadas por espacios, puntos o guiones: un celular o un fijo con
/// indicativo (la misma regla con la que se depuró la semilla de oficinas).
fn tiene_telefono(texto: &str) -> bool {
    let mut cifras = 0;
    for c in texto.chars() {
        if c.is_ascii_digit() {
            cifras += 1;
            if cifras >= 10 {
                return true;
            }
        } else if !matches!(c, ' ' | '.' | '-') {
            cifras = 0;
        }
    }
    false
}

/// Las oficinas, sin las que traen un teléfono en la dirección o en la nota (datos de una persona, no de la
/// oficina).
pub(crate) fn oficinas(libro: &Libro, informe: &mut Informe) -> Vec<OficinaLegada> {
    let Some(filas) = libro.hoja("Oficinas") else {
        return Vec::new();
    };
    filas
        .iter()
        .filter_map(|f| {
            informe.leida(Pestana::Oficinas);
            let departamento = celda(f, 0).split_whitespace().collect::<Vec<_>>().join(" ");
            let ciudad = recortar(celda(f, 1), 80).filter(|c| c.chars().count() >= 2);
            let direccion = celda(f, 2).split_whitespace().collect::<Vec<_>>().join(" ");
            let (Some(ciudad), 5..=250, 0..=60) =
                (ciudad, direccion.chars().count(), departamento.chars().count())
            else {
                informe.omitida(
                    Pestana::Oficinas,
                    "sin ciudad o sin una dirección de 5 a 250 caracteres",
                );
                return None;
            };
            if tiene_telefono(&direccion) || tiene_telefono(celda(f, 4)) {
                informe.omitida(Pestana::Oficinas, "con un teléfono en la dirección o en la nota");
                return None;
            }
            Some(OficinaLegada {
                departamento,
                ciudad,
                direccion,
                transportadora: recortar(celda(f, 3), 80),
                nota: recortar(celda(f, 4), 300),
            })
        })
        .collect()
}

/// Pedidos de la hoja «Pedidos Dropi» por día de creación (solo para comparar con la plataforma).
pub(crate) fn pedidos_por_dia(libro: &Libro) -> BTreeMap<String, i64> {
    let mut dias = BTreeMap::new();
    for f in libro.hoja("Pedidos Dropi").unwrap_or_default() {
        if let (Some(_), Some(dia)) = (pedido(celda(f, 0)), fecha(celda(f, 1))) {
            *dias.entry(dia).or_insert(0) += 1;
        }
    }
    dias
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn fechas_y_horas_como_las_cortaba_el_apps_script() {
        assert_eq!(fecha("2026-11-02 08:15").as_deref(), Some("2026-11-02"));
        assert_eq!(fecha("2026-02-30"), None);
        assert_eq!(fecha(""), None);
        assert_eq!(hora("08:15").as_deref(), Some("08:15"));
        assert_eq!(hora("8:05:59").as_deref(), Some("08:05"));
        assert_eq!(hora("manual"), None);
        assert_eq!(hora("25:00"), None);
    }

    #[test]
    fn un_telefono_son_diez_cifras_aunque_vayan_separadas() {
        assert!(tiene_telefono("CL 54 50 56 CEL 300 123 4567"));
        assert!(tiene_telefono("Tel. 601-555-1234 ext"));
        assert!(!tiene_telefono(
            "RECLAMA EN OFICINA - AGE/ANDES/ANT/COL/KR 51 50 87"
        ));
        assert!(!tiene_telefono("CL 10 # 20-30 BL 4 APTO 501"));
    }

    #[test]
    fn las_plantillas_de_aviso_se_reconocen_por_el_nombre() {
        assert_eq!(uso_de_plantilla("Aviso 1"), (Some(1), None));
        assert_eq!(uso_de_plantilla("aviso2 con anticipo"), (Some(2), Some(true)));
        assert_eq!(uso_de_plantilla("Aviso 12 especial"), (None, None));
        assert_eq!(uso_de_plantilla("Bienvenida"), (None, None));
    }
}
