//! ENV-09 · Los usos de las oficinas y las oficinas propuestas, a partir de las direcciones de los pedidos.
//!
//! Cuando el cliente reclama en una oficina, la empresa escribe en Dropi la dirección de la oficina después de una
//! frase: «RECLAMA EN OFICINA - AGE/ANDES/ANT/COL/KR 51 50 87» (así vienen las oficinas de ejemplo, ENV-07). Con
//! eso:
//!
//! - cada pedido cuya dirección es la de una oficina de la lista es un uso de esa oficina: de su ciudad, con la
//!   misma dirección o con algo más al final (el barrio que Dropi agrega); o, en otra ciudad escrita distinto
//!   («Cartagena» y «Cartagena de Indias»), la única oficina con exactamente la misma dirección;
//! - las direcciones de reclamo que no son de ninguna oficina, traen un número y se repiten en 2 pedidos o más de la
//!   misma ciudad se proponen como oficinas nuevas, con la transportadora que llevó más de esos pedidos (si
//!   empatan, la del más reciente).
//!
//! Se compara sin tildes, mayúsculas ni puntuación, y sin la frase. Una dirección de oficina sin la frase («Oficina
//! 502», el trabajo del cliente) no cuenta: es un dato del cliente, no una oficina.

use std::collections::HashMap;

use jiff::Timestamp;
use nucleo::texto::normalizar;

/// Los verbos de la frase de reclamo: «reclama en oficina», «recoger en la oficina»…
const VERBOS: [&str; 7] = [
    "reclama", "reclamar", "reclame", "recoge", "recoger", "retira", "retirar",
];

/// Cuántos pedidos con la misma dirección (de la misma ciudad) hacen falta para proponerla.
pub(crate) const PEDIDOS_PARA_PROPONER: u32 = 2;

/// Lo mínimo que debe tener la dirección de una oficina, sin la frase, para compararla.
const LARGO_MINIMO: usize = 5;

/// Las frases como las busca la base (sin tildes ni mayúsculas, con espacios simples): para traer solo las
/// direcciones que las tienen.
pub(crate) fn frases_de_reclamo() -> Vec<String> {
    VERBOS
        .iter()
        .flat_map(|v| [format!("{v} en oficina"), format!("{v} en la oficina")])
        .collect()
}

/// Las palabras de un texto, sin tildes, mayúsculas ni puntuación.
fn palabras(texto: &str) -> Vec<String> {
    normalizar(texto)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Dónde está la frase de reclamo entre las palabras: desde cuál y cuántas son.
fn frase(palabras: &[String]) -> Option<(usize, usize)> {
    let es = |i: usize, palabra: &str| palabras.get(i).is_some_and(|p| p == palabra);
    (0..palabras.len()).find_map(|i| {
        if !VERBOS.contains(&palabras[i].as_str()) || !es(i + 1, "en") {
            return None;
        }
        let j = if es(i + 2, "la") { i + 3 } else { i + 2 };
        palabras
            .get(j)
            .filter(|p| p.starts_with("oficina"))
            .map(|_| (i, j + 1 - i))
    })
}

/// La dirección de una oficina para comparar: sus palabras, sin la frase de reclamo si la tiene.
pub(crate) fn cuerpo(direccion: &str) -> String {
    let mut p = palabras(direccion);
    if let Some((desde, cuantas)) = frase(&p) {
        p.drain(desde..desde + cuantas);
    }
    p.join(" ")
}

/// Si la dirección de un pedido dice que el cliente reclama en una oficina, la de la oficina para comparar.
/// `None` si no lo dice o no trae la dirección.
pub(crate) fn reclamo(direccion: &str) -> Option<String> {
    let mut p = palabras(direccion);
    let (desde, cuantas) = frase(&p)?;
    p.drain(desde..desde + cuantas);
    let cuerpo = p.join(" ");
    (cuerpo.chars().count() >= LARGO_MINIMO).then_some(cuerpo)
}

/// Si la dirección de un pedido (para comparar) es la de la oficina: la misma, o la misma con algo más al final.
fn es_de(oficina: &str, pedido: &str) -> bool {
    oficina.chars().count() >= LARGO_MINIMO
        && pedido
            .strip_prefix(oficina)
            .is_some_and(|resto| resto.is_empty() || resto.starts_with(' '))
}

/// Dónde queda una oficina o un pedido: el municipio reconocido y la ciudad como se escribió.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Lugar<'a> {
    pub(crate) municipio: Option<i32>,
    pub(crate) departamento: &'a str,
    pub(crate) ciudad: &'a str,
}

impl Lugar<'_> {
    /// Como las oficinas de la ficha (ENV-08): el mismo municipio, o la misma ciudad escrita (sin tildes ni
    /// mayúsculas) y del mismo departamento si los dos lo dicen.
    pub(crate) fn misma_ciudad(&self, otro: &Lugar<'_>) -> bool {
        if self.municipio.is_some() && self.municipio == otro.municipio {
            return true;
        }
        let ciudad = normalizar(self.ciudad);
        let (uno, otro_departamento) = (normalizar(self.departamento), normalizar(otro.departamento));
        !ciudad.is_empty()
            && ciudad == normalizar(otro.ciudad)
            && (uno.is_empty() || otro_departamento.is_empty() || uno == otro_departamento)
    }

    /// Para agrupar las propuestas: el municipio o, si no se reconoció, el departamento y la ciudad escritos.
    fn clave(&self) -> String {
        self.municipio.map_or_else(
            || format!("{}|{}", normalizar(self.departamento), normalizar(self.ciudad)),
            |m| format!("m{m}"),
        )
    }
}

/// ENV-09 · Una dirección de los pedidos de la empresa, con su lugar y su transportadora, y cuántos pedidos la
/// tienen. La entregan los pedidos (ver `DireccionesDePedidos`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DireccionDePedidos {
    /// Como llegó de Dropi (la del pedido más reciente).
    pub direccion: String,
    pub departamento: String,
    pub ciudad: String,
    /// El municipio reconocido (ENV-06).
    pub municipio: Option<i32>,
    /// La transportadora reconocida.
    pub transportadora: Option<i16>,
    pub pedidos: u32,
    /// Cuándo se creó el más reciente.
    pub ultimo: Timestamp,
}

impl DireccionDePedidos {
    fn lugar(&self) -> Lugar<'_> {
        Lugar {
            municipio: self.municipio,
            departamento: &self.departamento,
            ciudad: &self.ciudad,
        }
    }
}

/// Una oficina de la empresa (también las desactivadas: sus pedidos no se proponen otra vez).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OficinaParaContar {
    pub(crate) id: i64,
    pub(crate) municipio: Option<i32>,
    pub(crate) departamento: String,
    pub(crate) ciudad: String,
    pub(crate) direccion: String,
}

impl OficinaParaContar {
    pub(crate) fn lugar(&self) -> Lugar<'_> {
        Lugar {
            municipio: self.municipio,
            departamento: &self.departamento,
            ciudad: &self.ciudad,
        }
    }
}

/// Una dirección de reclamo que no es de ninguna oficina: lo que se guarda como propuesta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PropuestaContada {
    /// El lugar y la dirección para comparar: una propuesta por cada una.
    pub(crate) clave: String,
    /// Del pedido más reciente.
    pub(crate) departamento: String,
    pub(crate) ciudad: String,
    pub(crate) municipio: Option<i32>,
    pub(crate) direccion: String,
    /// La que llevó más pedidos.
    pub(crate) transportadora: Option<i16>,
    pub(crate) pedidos: u32,
    pub(crate) ultimo: Timestamp,
}

/// Lo que dio contar las direcciones de los pedidos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Conteo {
    /// Los usos de cada oficina (todas; en 0 las que ningún pedido tiene).
    pub(crate) usos: Vec<(i64, u32)>,
    /// Las direcciones de reclamo sin oficina que se pueden proponer (con un número), aun las de un solo pedido.
    pub(crate) sin_oficina: Vec<PropuestaContada>,
    /// Los pedidos que se reclaman en oficina.
    pub(crate) pedidos: u32,
    /// Cuántos de ellos van a una oficina de la lista.
    pub(crate) en_la_lista: u32,
}

/// Una propuesta ya guardada, lo que hace falta para renovarla.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Guardada<'a> {
    pub(crate) id: i64,
    pub(crate) clave: &'a str,
    pub(crate) descartada: bool,
}

/// Qué hacer con las propuestas guardadas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Renovacion {
    /// Se crean o se actualizan: las de 2 pedidos o más y las descartadas que algún pedido aún tiene (siguen
    /// descartadas).
    pub(crate) guardar: Vec<PropuestaContada>,
    /// Las demás.
    pub(crate) borrar: Vec<i64>,
    /// Las que quedan a la vista (sin descartar).
    pub(crate) a_la_vista: u32,
}

/// La oficina de una dirección de reclamo (ver el comentario del módulo); entre las de su ciudad gana la de
/// dirección más larga (la más precisa).
fn oficina_de<'a>(
    oficinas: &'a [(&'a OficinaParaContar, String)],
    lugar: &Lugar<'_>,
    pedido: &str,
) -> Option<&'a OficinaParaContar> {
    let de_su_ciudad = oficinas
        .iter()
        .filter(|(o, cuerpo)| es_de(cuerpo, pedido) && o.lugar().misma_ciudad(lugar))
        .max_by_key(|(o, cuerpo)| (cuerpo.len(), std::cmp::Reverse(o.id)))
        .map(|(o, _)| *o);
    de_su_ciudad.or_else(|| {
        let mut iguales = oficinas.iter().filter(|(_, cuerpo)| cuerpo == pedido);
        match (iguales.next(), iguales.next()) {
            (Some((o, _)), None) => Some(*o),
            _ => None,
        }
    })
}

/// Una propuesta que se va armando con las direcciones de su clave.
struct Acumulada<'a> {
    reciente: &'a DireccionDePedidos,
    pedidos: u32,
    /// Cuántos pedidos llevó cada transportadora y cuándo fue el último.
    por_transportadora: HashMap<Option<i16>, (u32, Timestamp)>,
}

/// ENV-09 · Cuenta los usos de cada oficina y las direcciones de reclamo que no son de ninguna.
pub(crate) fn contar(oficinas: &[OficinaParaContar], direcciones: &[DireccionDePedidos]) -> Conteo {
    let con_cuerpo: Vec<(&OficinaParaContar, String)> =
        oficinas.iter().map(|o| (o, cuerpo(&o.direccion))).collect();
    let mut usos: HashMap<i64, u32> = HashMap::new();
    let mut acumuladas: HashMap<String, Acumulada<'_>> = HashMap::new();
    let (mut pedidos, mut en_la_lista) = (0, 0);
    for d in direcciones {
        let Some(del_pedido) = reclamo(&d.direccion) else {
            continue;
        };
        pedidos += d.pedidos;
        let lugar = d.lugar();
        if let Some(oficina) = oficina_de(&con_cuerpo, &lugar, &del_pedido) {
            *usos.entry(oficina.id).or_default() += d.pedidos;
            en_la_lista += d.pedidos;
            continue;
        }
        if !del_pedido.chars().any(|c| c.is_ascii_digit()) {
            continue;
        }
        let acumulada = acumuladas
            .entry(format!("{}·{del_pedido}", lugar.clave()))
            .or_insert_with(|| Acumulada {
                reciente: d,
                pedidos: 0,
                por_transportadora: HashMap::new(),
            });
        acumulada.pedidos += d.pedidos;
        let (n, ultimo) = acumulada
            .por_transportadora
            .entry(d.transportadora)
            .or_insert((0, d.ultimo));
        *n += d.pedidos;
        *ultimo = (*ultimo).max(d.ultimo);
        if d.ultimo > acumulada.reciente.ultimo {
            acumulada.reciente = d;
        }
    }
    let mut sin_oficina: Vec<PropuestaContada> = acumuladas
        .into_iter()
        .map(|(clave, a)| {
            // La que más llevó; si empatan, la del pedido más reciente (y si no, la de menor número, para
            // que no cambie de una revisión a otra).
            let transportadora = a
                .por_transportadora
                .iter()
                .filter(|(t, _)| t.is_some())
                .max_by_key(|(t, (n, ultimo))| (*n, *ultimo, std::cmp::Reverse(**t)))
                .and_then(|(t, _)| *t);
            PropuestaContada {
                clave,
                departamento: a.reciente.departamento.clone(),
                ciudad: a.reciente.ciudad.clone(),
                municipio: a.reciente.municipio,
                direccion: a.reciente.direccion.trim().to_owned(),
                transportadora,
                pedidos: a.pedidos,
                ultimo: a.reciente.ultimo,
            }
        })
        .collect();
    sin_oficina.sort_by(|a, b| b.pedidos.cmp(&a.pedidos).then_with(|| a.clave.cmp(&b.clave)));
    Conteo {
        usos: oficinas
            .iter()
            .map(|o| (o.id, usos.get(&o.id).copied().unwrap_or(0)))
            .collect(),
        sin_oficina,
        pedidos,
        en_la_lista,
    }
}

/// ENV-09 · Renueva las propuestas guardadas con las contadas.
pub(crate) fn renovar(sin_oficina: Vec<PropuestaContada>, guardadas: &[Guardada<'_>]) -> Renovacion {
    let descartadas: HashMap<&str, i64> = guardadas
        .iter()
        .filter(|g| g.descartada)
        .map(|g| (g.clave, g.id))
        .collect();
    let guardar: Vec<PropuestaContada> = sin_oficina
        .into_iter()
        .filter(|p| p.pedidos >= PEDIDOS_PARA_PROPONER || descartadas.contains_key(p.clave.as_str()))
        .collect();
    let a_la_vista = guardar
        .iter()
        .filter(|p| !descartadas.contains_key(p.clave.as_str()))
        .count();
    let borrar = guardadas
        .iter()
        .filter(|g| !guardar.iter().any(|p| p.clave == g.clave))
        .map(|g| g.id)
        .collect();
    Renovacion {
        guardar,
        borrar,
        a_la_vista: u32::try_from(a_la_vista).unwrap_or(u32::MAX),
    }
}

/// Si una oficina nueva o editada es la de una propuesta (la misma regla que para los pedidos): entonces la
/// propuesta se borra y sus pedidos pasan a ser usos de la oficina.
pub(crate) fn absorbe(oficina: &OficinaParaContar, lugar: &Lugar<'_>, direccion: &str) -> bool {
    let (de_la_oficina, propuesta) = (cuerpo(&oficina.direccion), cuerpo(direccion));
    (es_de(&de_la_oficina, &propuesta) && oficina.lugar().misma_ciudad(lugar))
        || (de_la_oficina.chars().count() >= LARGO_MINIMO && de_la_oficina == propuesta)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn direccion(texto: &str, ciudad: &str, municipio: Option<i32>, pedidos: u32) -> DireccionDePedidos {
        DireccionDePedidos {
            direccion: texto.into(),
            departamento: "ANTIOQUIA".into(),
            ciudad: ciudad.into(),
            municipio,
            transportadora: Some(4),
            pedidos,
            ultimo: "2026-12-10T15:00:00Z".parse().unwrap(),
        }
    }

    fn oficina(id: i64, ciudad: &str, municipio: Option<i32>, texto: &str) -> OficinaParaContar {
        OficinaParaContar {
            id,
            municipio,
            departamento: "Antioquia".into(),
            ciudad: ciudad.into(),
            direccion: texto.into(),
        }
    }

    const MEDELLIN: Option<i32> = Some(1);
    const ENVIGADO: Option<i32> = Some(2);

    #[test]
    fn la_frase_de_reclamo_se_reconoce_sin_tildes_ni_puntuacion() {
        assert_eq!(
            reclamo("RECLAMA EN OFICINA - AGE/ANDES/ANT/COL/KR 51 50 87").as_deref(),
            Some("age andes ant col kr 51 50 87")
        );
        assert_eq!(
            reclamo("  Recoger en la Oficina: Cra. 43A #1-50, local 10 ").as_deref(),
            Some("cra 43a 1 50 local 10")
        );
        assert_eq!(
            reclamo("Barrio Centro, retirar en oficina Calle 5 # 4-10").as_deref(),
            Some("barrio centro calle 5 4 10"),
            "la frase puede ir en medio"
        );
        for sin_reclamo in [
            "Edificio Torre Sur oficina 502",
            "Calle 10 # 5-20",
            "OFICINA DE INTERRAPIDISIMO",
            "RECLAMA EN OFICINA",
            "RECLAMA EN OFICINA - KR 5",
            "",
        ] {
            assert_eq!(reclamo(sin_reclamo), None, "{sin_reclamo}");
        }
        assert_eq!(cuerpo("RECLAMA EN OFICINA - Calle 30 # 65-20"), "calle 30 65 20");
        assert_eq!(
            cuerpo("Carrera 43A # 1-50, local 10"),
            "carrera 43a 1 50 local 10"
        );
        assert!(frases_de_reclamo().contains(&"reclama en oficina".to_owned()));
        assert!(frases_de_reclamo().contains(&"recoger en la oficina".to_owned()));
    }

    #[test]
    fn la_misma_ciudad_es_el_mismo_municipio_o_el_mismo_nombre_y_departamento() {
        let lugar = |municipio, departamento, ciudad| Lugar {
            municipio,
            departamento,
            ciudad,
        };
        assert!(lugar(MEDELLIN, "", "Medellín").misma_ciudad(&lugar(MEDELLIN, "ANTIOQUIA", "MEDELLIN D.C.")));
        assert!(lugar(None, "Antioquia", "Medellín").misma_ciudad(&lugar(MEDELLIN, "ANTIOQUIA", "MEDELLIN")));
        assert!(lugar(None, "", "Granada").misma_ciudad(&lugar(None, "META", "GRANADA")));
        assert!(!lugar(None, "Antioquia", "Granada").misma_ciudad(&lugar(None, "META", "GRANADA")));
        assert!(!lugar(MEDELLIN, "Antioquia", "Medellín").misma_ciudad(&lugar(
            ENVIGADO,
            "ANTIOQUIA",
            "ENVIGADO"
        )));
        assert!(!lugar(None, "", "").misma_ciudad(&lugar(None, "", "")));
    }

    #[test]
    fn cada_pedido_a_una_oficina_de_la_lista_es_un_uso() {
        let oficinas = [
            oficina(1, "Medellín", MEDELLIN, "RECLAMA EN OFICINA - Calle 30 # 65-20"),
            oficina(2, "Medellín", MEDELLIN, "Calle 30 # 65-20 local 2"),
            oficina(
                3,
                "Envigado",
                ENVIGADO,
                "RECLAMA EN OFICINA - Calle 38 Sur # 43-10",
            ),
            oficina(
                4,
                "Cartagena de Indias",
                None,
                "RECLAMA EN OFICINA - COL/CARTAGENA/BOLI/COL/DG 21 48 81",
            ),
            oficina(5, "Bello", Some(3), "Cra 50 # 50-50"),
        ];
        let direcciones = [
            direccion("RECLAMA EN OFICINA - CALLE 30 # 65-20", "MEDELLIN", MEDELLIN, 3),
            direccion(
                "reclama en oficina - calle 30 # 65-20 - Centro",
                "MEDELLIN",
                MEDELLIN,
                1,
            ),
            direccion(
                "RECLAMA EN OFICINA - Calle 30 # 65-20 local 2",
                "MEDELLIN",
                MEDELLIN,
                2,
            ),
            // La de Envigado, pero el pedido es de Medellín y la dirección no es exactamente la misma.
            direccion(
                "RECLAMA EN OFICINA - Calle 38 Sur # 43-10 Centro",
                "MEDELLIN",
                MEDELLIN,
                1,
            ),
            // La única con esa dirección exacta, aunque la ciudad se escriba distinto.
            direccion(
                "RECLAMA EN OFICINA - COL/CARTAGENA/BOLI/COL/DG 21 48 81",
                "CARTAGENA",
                None,
                2,
            ),
            // Sin la frase, aunque sea la dirección de una oficina: no cuenta.
            direccion("Cra 50 # 50-50", "BELLO", Some(3), 7),
        ];
        let conteo = contar(&oficinas, &direcciones);
        assert_eq!(conteo.usos, [(1, 4), (2, 2), (3, 0), (4, 2), (5, 0)]);
        assert_eq!((conteo.pedidos, conteo.en_la_lista), (9, 8));
        assert_eq!(conteo.sin_oficina.len(), 1);
        assert_eq!(conteo.sin_oficina[0].clave, "m1·calle 38 sur 43 10 centro");
    }

    #[test]
    fn las_direcciones_sin_oficina_se_agrupan_por_ciudad_con_la_transportadora_que_mas_llevo() {
        let mut d1 = direccion(
            "RECLAMA EN OFICINA - AGE/YARUMAL/ANT/COL/CL 20 19 51",
            "YARUMAL",
            Some(9),
            2,
        );
        d1.transportadora = Some(4);
        let mut d2 = direccion(
            "Reclama en oficina: age/yarumal/ant/col/cl 20 19 51",
            "Yarumal",
            Some(9),
            3,
        );
        d2.transportadora = Some(1);
        d2.ultimo = "2026-12-11T10:00:00Z".parse().unwrap();
        let mut d3 = d1.clone();
        d3.transportadora = None;
        // La misma dirección en otra ciudad sin reconocer es otra propuesta.
        let d4 = direccion(
            "RECLAMA EN OFICINA - AGE/YARUMAL/ANT/COL/CL 20 19 51",
            "Llanos de Cuivá",
            None,
            1,
        );
        // Sin número no es una dirección para proponer.
        let d5 = direccion(
            "RECLAMA EN OFICINA - Interrapidísimo del centro",
            "YARUMAL",
            Some(9),
            4,
        );
        // Un pedido con cada una: gana la del más reciente, aunque tenga un número mayor.
        let mut d6 = direccion("RECLAMA EN OFICINA - KR 21 21 32", "YARUMAL", Some(9), 1);
        d6.transportadora = Some(2);
        let mut d7 = d6.clone();
        d7.transportadora = Some(3);
        d7.ultimo = "2026-12-11T08:00:00Z".parse().unwrap();
        let conteo = contar(&[], &[d1, d2, d3, d4, d5, d6, d7]);
        assert_eq!(conteo.pedidos, 14);
        assert_eq!(conteo.en_la_lista, 0);
        let [yarumal, empate, cuiva] = conteo.sin_oficina.as_slice() else {
            panic!("tres propuestas: {:?}", conteo.sin_oficina);
        };
        assert_eq!(empate.pedidos, 2);
        assert_eq!(empate.transportadora, Some(3), "la del pedido más reciente");
        assert_eq!(yarumal.clave, "m9·age yarumal ant col cl 20 19 51");
        assert_eq!(yarumal.pedidos, 7);
        assert_eq!(
            yarumal.transportadora,
            Some(1),
            "la que más pedidos llevó (3 contra 2)"
        );
        assert_eq!(yarumal.ciudad, "Yarumal", "los datos del pedido más reciente");
        assert_eq!(
            yarumal.direccion,
            "Reclama en oficina: age/yarumal/ant/col/cl 20 19 51"
        );
        assert_eq!(
            cuiva.clave,
            "antioquia|llanos de cuiva·age yarumal ant col cl 20 19 51"
        );
        assert_eq!(cuiva.pedidos, 1);
    }

    #[test]
    fn se_proponen_las_de_dos_pedidos_y_una_descartada_sigue_descartada() {
        let propuesta = |clave: &str, pedidos| PropuestaContada {
            clave: clave.into(),
            departamento: String::new(),
            ciudad: "Yarumal".into(),
            municipio: None,
            direccion: clave.into(),
            transportadora: None,
            pedidos,
            ultimo: "2026-12-10T15:00:00Z".parse().unwrap(),
        };
        let guardadas = [
            Guardada {
                id: 1,
                clave: "a",
                descartada: false,
            },
            Guardada {
                id: 2,
                clave: "b",
                descartada: true,
            },
            Guardada {
                id: 3,
                clave: "c",
                descartada: false,
            },
            Guardada {
                id: 4,
                clave: "d",
                descartada: true,
            },
            Guardada {
                id: 5,
                clave: "e",
                descartada: false,
            },
        ];
        let renovacion = renovar(
            vec![
                propuesta("a", 5),
                propuesta("b", 1),
                propuesta("c", 1),
                propuesta("nueva", 2),
                propuesta("sola", 1),
            ],
            &guardadas,
        );
        let claves: Vec<&str> = renovacion.guardar.iter().map(|p| p.clave.as_str()).collect();
        assert_eq!(claves, ["a", "b", "nueva"]);
        assert_eq!(
            renovacion.borrar,
            [3, 4, 5],
            "c bajó a un pedido; d y e ya no están en ningún pedido"
        );
        assert_eq!(renovacion.a_la_vista, 2);
    }

    #[test]
    fn una_oficina_nueva_absorbe_la_propuesta_de_su_direccion() {
        let nueva = oficina(
            9,
            "Yarumal",
            Some(9),
            "RECLAMA EN OFICINA - AGE/YARUMAL/ANT/COL/CL 20 19 51",
        );
        let yarumal = Lugar {
            municipio: Some(9),
            departamento: "ANTIOQUIA",
            ciudad: "YARUMAL",
        };
        let otra_ciudad = Lugar {
            municipio: None,
            departamento: "",
            ciudad: "Llanos de Cuivá",
        };
        assert!(absorbe(
            &nueva,
            &yarumal,
            "RECLAMA EN OFICINA - AGE/YARUMAL/ANT/COL/CL 20 19 51"
        ));
        assert!(absorbe(
            &nueva,
            &yarumal,
            "RECLAMA EN OFICINA - AGE/YARUMAL/ANT/COL/CL 20 19 51 LC 2"
        ));
        assert!(absorbe(
            &nueva,
            &otra_ciudad,
            "reclama en oficina age/yarumal/ant/col/cl 20 19 51"
        ));
        assert!(!absorbe(
            &nueva,
            &otra_ciudad,
            "RECLAMA EN OFICINA - AGE/YARUMAL/ANT/COL/CL 20 19 51 LC 2"
        ));
        assert!(!absorbe(
            &nueva,
            &yarumal,
            "RECLAMA EN OFICINA - AGE/YARUMAL/ANT/COL/CL 20 19"
        ));
    }
}
