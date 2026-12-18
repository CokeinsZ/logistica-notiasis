//! WhatsApp de un pedido (NOT-02, NOT-03, NOT-10 y NOT-11): qué plantillas sirven para él, cuál se elige sola al
//! guardar un aviso y con qué datos se rellenan (también los precios por cantidad de sus productos). Las plantillas
//! las guarda `notificaciones`; aquí llegan ya leídas.

use std::borrow::Cow;
use std::collections::HashMap;

use jiff::civil::Date;

use super::Pedido;

/// Una plantilla de WhatsApp activa de la empresa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Plantilla {
    pub(crate) id: i64,
    pub(crate) nombre: String,
    /// Para el aviso 1 o el 2 (NOT-03); `None`, para cualquier momento.
    pub(crate) para_aviso: Option<u8>,
    /// `Some(true)`: solo si se espera anticipo; `Some(false)`: solo si no; `None`: en los dos casos.
    pub(crate) con_anticipo: Option<bool>,
    /// Los productos del catálogo para cuyos pedidos sale; vacío, para cualquier producto.
    pub(crate) productos: Vec<i64>,
    pub(crate) mensaje: String,
    /// NOT-10 · Los datos que salen marcados para `{datos}`.
    pub(crate) datos: Vec<String>,
}

/// La transportadora de un pedido en el catálogo de `envios`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Transportadora {
    pub(crate) nombre: String,
    /// La página de rastreo, con `{guia}` donde va el número de guía.
    pub(crate) url_rastreo: Option<String>,
}

/// NOT-11 · `{precio_1}` a `{precio_20}`: las claves de `notificaciones::api::VARIABLES` (una por cada cantidad que
/// admite el catálogo).
const PRECIO_DE: [&str; 20] = [
    "precio_1",
    "precio_2",
    "precio_3",
    "precio_4",
    "precio_5",
    "precio_6",
    "precio_7",
    "precio_8",
    "precio_9",
    "precio_10",
    "precio_11",
    "precio_12",
    "precio_13",
    "precio_14",
    "precio_15",
    "precio_16",
    "precio_17",
    "precio_18",
    "precio_19",
    "precio_20",
];

/// NOT-11 · Los precios por cantidad (combos) de hoy de un producto del catálogo que va en el pedido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PreciosDelProducto {
    pub(crate) producto: i64,
    /// Como lo nombra el pedido (su primera línea de ese producto), igual que en `{producto}`.
    pub(crate) nombre: String,
    /// (cantidad, precio en la unidad menor de la moneda del pedido), de menor a mayor cantidad.
    pub(crate) precios: Vec<(u32, i64)>,
}

/// Lo que hace falta, además del pedido, para rellenar sus mensajes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ContextoDelMensaje {
    /// El monto del anticipo: el registrado o el de los ajustes.
    pub(crate) anticipo: i64,
    pub(crate) hoy: Date,
    /// El nombre visible de quien envía el mensaje.
    pub(crate) quien_envia: String,
    /// El de la empresa, para `{tienda}` si el pedido no trae el de su tienda.
    pub(crate) empresa: String,
    /// La del catálogo, si se reconoció la del pedido.
    pub(crate) transportadora: Option<Transportadora>,
    /// GES-19 · La dirección de la oficina donde reclamarlo (`{oficina}`), en los mensajes de oficina.
    pub(crate) oficina: Option<String>,
    /// NOT-11 · Los precios por cantidad de hoy de los productos del pedido que los tienen (para `{precio_2}`,
    /// `{precios}`…), en el orden de sus líneas.
    pub(crate) precios: Vec<PreciosDelProducto>,
}

impl Plantilla {
    pub(crate) fn de_producto(&self) -> bool {
        !self.productos.is_empty()
    }

    /// Sirve para un pedido con esos productos del catálogo: sin productos, o si alguno es de los suyos.
    fn sirve_para(&self, productos: &[i64]) -> bool {
        !self.de_producto() || productos.iter().any(|p| self.productos.contains(p))
    }

    fn sirve_con_anticipo(&self, anticipo: bool) -> bool {
        self.con_anticipo.is_none_or(|con| con == anticipo)
    }
}

/// Las plantillas que sirven para un pedido con esos productos del catálogo: primero las de sus productos y luego las
/// generales, cada grupo en el orden en que llegan (el que eligió la empresa).
pub(crate) fn para_el_pedido<'a>(plantillas: &'a [Plantilla], productos: &[i64]) -> Vec<&'a Plantilla> {
    let mut lista: Vec<&Plantilla> = plantillas.iter().filter(|p| p.sirve_para(productos)).collect();
    lista.sort_by_key(|p| !p.de_producto());
    lista
}

/// NOT-03 · La plantilla que se abre sola al guardar un aviso: las del aviso que sirven para el pedido; si
/// se espera anticipo, mejor las hechas para anticipo (y si no, las hechas para sin anticipo); luego, mejor
/// las de su producto. Solo si queda **exactamente una**: si hay varias o ninguna, la persona elige.
pub(crate) fn sugerida<'a>(
    plantillas: &'a [Plantilla],
    productos: &[i64],
    aviso: u8,
    anticipo: bool,
) -> Option<&'a Plantilla> {
    let candidatas: Vec<&Plantilla> = para_el_pedido(plantillas, productos)
        .into_iter()
        .filter(|p| p.para_aviso == Some(aviso) && p.sirve_con_anticipo(anticipo))
        .collect();
    let exactas: Vec<&Plantilla> = candidatas
        .iter()
        .copied()
        .filter(|p| p.con_anticipo == Some(anticipo))
        .collect();
    let candidatas = if exactas.is_empty() { candidatas } else { exactas };
    let de_producto: Vec<&Plantilla> = candidatas.iter().copied().filter(|p| p.de_producto()).collect();
    let candidatas = if de_producto.is_empty() {
        candidatas
    } else {
        de_producto
    };
    match candidatas.as_slice() {
        [unica] => Some(unica),
        _ => None,
    }
}

/// GES-18 · La plantilla que se abre sola cuando no hay avisos (las de novedades): la única que sirve para el
/// pedido o, si hay varias, la única de su producto.
pub(crate) fn unica<'a>(plantillas: &'a [Plantilla], productos: &[i64]) -> Option<&'a Plantilla> {
    let candidatas = para_el_pedido(plantillas, productos);
    let de_producto: Vec<&Plantilla> = candidatas.iter().copied().filter(|p| p.de_producto()).collect();
    match (de_producto.as_slice(), candidatas.as_slice()) {
        ([unica], _) | ([], [unica]) => Some(unica),
        _ => None,
    }
}

/// Los datos del pedido para rellenar las plantillas (`{nombre}`, `{valor}`…), con las claves de
/// `notificaciones::api::VARIABLES`. Un dato que el pedido no tiene (p. ej. la guía antes de que Dropi la genere)
/// queda vacío.
pub(crate) fn variables(pedido: &Pedido, contexto: &ContextoDelMensaje) -> Vec<(&'static str, String)> {
    let productos: Vec<&str> = pedido.lineas.iter().map(|l| l.nombre.trim()).collect();
    let anticipo = contexto.anticipo;
    let guia = pedido.guia.as_deref().map(str::trim).unwrap_or_default();
    let transportadora = contexto
        .transportadora
        .as_ref()
        .map_or_else(|| pedido.transportadora.trim().to_owned(), |t| t.nombre.clone());
    let rastreo = contexto
        .transportadora
        .as_ref()
        .and_then(|t| t.url_rastreo.as_deref())
        .and_then(|url| enlace_de_rastreo(url, guia))
        .unwrap_or_default();
    let tienda = pedido
        .tienda
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .unwrap_or(&contexto.empresa)
        .to_owned();
    let mut valores = vec![
        ("pedido", pedido.id_externo.to_string()),
        ("fecha", fecha(pedido.fecha_creacion, contexto.hoy)),
        ("producto", productos.join(", ")),
        ("detalle", pedido.productos_con_cantidad()),
        ("cantidad", pedido.unidades().to_string()),
        ("valor", dinero(pedido.total, &pedido.moneda)),
        ("anticipo", dinero(anticipo, &pedido.moneda)),
        ("resto", dinero((pedido.total - anticipo).max(0), &pedido.moneda)),
        ("nombre", primer_nombre(&pedido.nombre_cliente)),
        ("nombre_completo", nombre_completo(&pedido.nombre_cliente)),
        ("celular", pedido.telefono.trim().to_owned()),
        ("direccion", pedido.direccion.clone()),
        ("ciudad", pedido.ciudad.clone()),
        ("departamento", pedido.departamento.clone()),
        ("transportadora", transportadora),
        ("guia", guia.to_owned()),
        ("rastreo", rastreo),
        (
            "novedad",
            pedido.novedad_vigente().unwrap_or_default().trim().to_owned(),
        ),
        ("oficina", contexto.oficina.clone().unwrap_or_default()),
        ("tienda", tienda),
        ("mi_nombre", primer_nombre(&contexto.quien_envia)),
    ];
    let todos: Vec<&PreciosDelProducto> = contexto.precios.iter().collect();
    valores.extend(variables_de_precios(&todos, &pedido.moneda));
    valores
}

/// Los datos del pedido para una de sus plantillas: los de [`variables`] (`valores`), salvo los precios en una
/// plantilla de unos productos, que son solo de esos productos (NOT-11).
pub(crate) fn variables_de<'a>(
    plantilla: &Plantilla,
    pedido: &Pedido,
    contexto: &ContextoDelMensaje,
    valores: &'a [(&'static str, String)],
) -> Cow<'a, [(&'static str, String)]> {
    if !plantilla.de_producto() || !lleva_precios(&plantilla.mensaje) {
        return Cow::Borrowed(valores);
    }
    let suyos: Vec<&PreciosDelProducto> = contexto
        .precios
        .iter()
        .filter(|p| plantilla.productos.contains(&p.producto))
        .collect();
    let precios = variables_de_precios(&suyos, &pedido.moneda);
    Cow::Owned(
        valores
            .iter()
            .map(|(clave, valor)| {
                let valor = precios
                    .iter()
                    .find(|(de_precio, _)| de_precio == clave)
                    .map_or_else(|| valor.clone(), |(_, precio)| precio.clone());
                (*clave, valor)
            })
            .collect(),
    )
}

/// NOT-11 · El mensaje escribe algún precio (`{precio_2}`, `{precios}`…): solo entonces se leen los del catálogo.
pub(crate) fn lleva_precios(mensaje: &str) -> bool {
    mensaje.contains("{precio")
}

/// NOT-11 · Las variables de los precios de unos productos: `{precio_1}` a `{precio_20}`, el de cada cantidad del
/// primero que tiene precios (vacío si no tiene esa cantidad: así todos los de un mensaje son del mismo producto), y
/// `{precios}`, la lista de todos ([`lista_de_precios`]).
fn variables_de_precios(productos: &[&PreciosDelProducto], moneda: &str) -> Vec<(&'static str, String)> {
    let primero = productos.iter().find(|p| !p.precios.is_empty());
    let mut valores: Vec<(&'static str, String)> = PRECIO_DE
        .iter()
        .zip(1_u32..)
        .map(|(clave, cantidad)| {
            let precio = primero
                .and_then(|p| p.precios.iter().find(|(n, _)| *n == cantidad))
                .map(|(_, precio)| dinero(*precio, moneda))
                .unwrap_or_default();
            (*clave, precio)
        })
        .collect();
    valores.push(("precios", lista_de_precios(productos.iter().copied(), moneda)));
    valores
}

/// NOT-11 · Los productos del catálogo del pedido con sus precios por cantidad (`precios`: los de hoy de cada
/// producto), en el orden de sus líneas y sin repetir. Los que no tienen precios no van.
pub(crate) fn precios_del_pedido(
    pedido: &Pedido,
    precios: &HashMap<i64, Vec<(u32, i64)>>,
) -> Vec<PreciosDelProducto> {
    let mut lista: Vec<PreciosDelProducto> = Vec::new();
    for linea in &pedido.lineas {
        let Some(producto) = linea.producto else {
            continue;
        };
        if lista.iter().any(|p| p.producto == producto) {
            continue;
        }
        if let Some(suyos) = precios.get(&producto).filter(|p| !p.is_empty()) {
            lista.push(PreciosDelProducto {
                producto,
                nombre: linea.nombre.trim().to_owned(),
                precios: suyos.clone(),
            });
        }
    }
    lista
}

/// NOT-11 · `{precios}`: los precios por cantidad de unos productos, uno por línea, con lo que se ahorra frente a
/// comprar cada unidad por separado («• 2 unidades: $99.000 (ahorras $19.000)»: solo si el producto tiene precio
/// de una unidad y el combo sale más barato). Con varios productos, la lista de cada uno va bajo su nombre en
/// negrilla, separada de la otra por una línea en blanco. Sin precios, vacío.
pub(crate) fn lista_de_precios<'a>(
    productos: impl IntoIterator<Item = &'a PreciosDelProducto>,
    moneda: &str,
) -> String {
    let productos: Vec<&PreciosDelProducto> =
        productos.into_iter().filter(|p| !p.precios.is_empty()).collect();
    let con_nombre = productos.len() > 1;
    productos
        .iter()
        .map(|p| {
            let de_una = p
                .precios
                .iter()
                .find(|(cantidad, _)| *cantidad == 1)
                .map(|(_, precio)| *precio);
            let mut lineas: Vec<String> = Vec::with_capacity(p.precios.len() + 1);
            if con_nombre && !p.nombre.is_empty() {
                lineas.push(format!("*{}*", p.nombre));
            }
            for &(cantidad, precio) in &p.precios {
                let unidades = if cantidad == 1 {
                    "1 unidad".to_owned()
                } else {
                    format!("{cantidad} unidades")
                };
                let ahorro = de_una.map_or(0, |una| {
                    una.saturating_mul(i64::from(cantidad)).saturating_sub(precio)
                });
                lineas.push(if ahorro > 0 {
                    format!(
                        "• {unidades}: {} (ahorras {})",
                        dinero(precio, moneda),
                        dinero(ahorro, moneda)
                    )
                } else {
                    format!("• {unidades}: {}", dinero(precio, moneda))
                });
            }
            lineas.join("\n")
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Una palabra con la inicial en mayúscula y lo demás en minúscula: «GÓMEZ» → «Gómez».
fn capitalizada(palabra: &str) -> String {
    let mut letras = palabra.chars();
    letras.next().map_or_else(String::new, |inicial| {
        inicial
            .to_uppercase()
            .chain(letras.flat_map(char::to_lowercase))
            .collect()
    })
}

/// «LAURA GÓMEZ» → «Laura».
fn primer_nombre(nombre: &str) -> String {
    capitalizada(nombre.split_whitespace().next().unwrap_or_default())
}

/// «LAURA DE LA CRUZ» → «Laura de la Cruz».
fn nombre_completo(nombre: &str) -> String {
    const PARTICULAS: [&str; 6] = ["de", "del", "la", "las", "los", "y"];
    nombre
        .split_whitespace()
        .enumerate()
        .map(|(i, palabra)| {
            let minuscula = palabra.to_lowercase();
            if i > 0 && PARTICULAS.contains(&minuscula.as_str()) {
                minuscula
            } else {
                capitalizada(palabra)
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// El día del pedido como se escribe en un mensaje: «4 de diciembre», con el año si no es el de hoy.
fn fecha(dia: Date, hoy: Date) -> String {
    const MESES: [&str; 12] = [
        "enero",
        "febrero",
        "marzo",
        "abril",
        "mayo",
        "junio",
        "julio",
        "agosto",
        "septiembre",
        "octubre",
        "noviembre",
        "diciembre",
    ];
    let mes = MESES[usize::try_from(dia.month() - 1).unwrap_or_default()];
    if dia.year() == hoy.year() {
        format!("{} de {mes}", dia.day())
    } else {
        format!("{} de {mes} de {}", dia.day(), dia.year())
    }
}

/// La página de rastreo con la guía puesta. Sin guía, o con una que no parece un número de guía (solo letras,
/// números y guiones), no hay enlace: nunca se arma una dirección con otra cosa adentro.
fn enlace_de_rastreo(url: &str, guia: &str) -> Option<String> {
    let valida =
        !guia.is_empty() && guia.len() <= 40 && guia.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    (valida && url.contains("{guia}")).then(|| url.replace("{guia}", guia))
}

/// Un monto en la unidad menor de su moneda, como se escribe en un mensaje al cliente de ese país: «$99.000» en
/// pesos colombianos y «Q1,234.50» en quetzales (en Guatemala la coma separa los miles y el punto, los
/// centavos); en otras monedas, con su código y dos decimales («USD 150.50»).
pub(crate) fn dinero(valor: i64, moneda: &str) -> String {
    let agrupado = |n: u64, separador: &str| {
        let digitos = n.to_string();
        let mut grupos: Vec<&str> = Vec::new();
        let mut fin = digitos.len();
        while fin > 3 {
            grupos.push(&digitos[fin - 3..fin]);
            fin -= 3;
        }
        grupos.push(&digitos[..fin]);
        grupos.reverse();
        grupos.join(separador)
    };
    let signo = if valor < 0 { "-" } else { "" };
    let absoluto = valor.unsigned_abs();
    let con_centavos = |simbolo: &str| {
        format!(
            "{signo}{simbolo}{}.{:02}",
            agrupado(absoluto / 100, ","),
            absoluto % 100
        )
    };
    match moneda {
        "COP" => format!("{signo}${}", agrupado(absoluto, ".")),
        "GTQ" => con_centavos("Q"),
        otra => con_centavos(&format!("{otra} ")),
    }
}

/// NOT-02 · El número para `https://wa.me/<numero>` de un celular que no se reconoció como del país de la cuenta
/// de Dropi (sin cliente): si ya trae el prefijo de su país (de 11 a 15 dígitos, sin los ceros de marcar al
/// exterior), tal cual, como el sistema anterior. Así se le escribe, p. ej., a un cliente con su WhatsApp de
/// Venezuela (+58). Uno incompleto no da enlace: se muestra para escribirle a mano.
pub(crate) fn numero_con_prefijo(telefono: &str) -> Option<String> {
    let digitos: String = telefono.chars().filter(char::is_ascii_digit).collect();
    let digitos = digitos.trim_start_matches('0');
    (11..=15).contains(&digitos.len()).then(|| digitos.to_owned())
}

#[cfg(test)]
mod pruebas {
    use jiff::civil::date;

    use super::*;
    use crate::dominio::pedido::pruebas::pedido;

    fn plantilla(id: i64, aviso: Option<u8>, anticipo: Option<bool>, productos: &[i64]) -> Plantilla {
        Plantilla {
            id,
            nombre: format!("Plantilla {id}"),
            para_aviso: aviso,
            con_anticipo: anticipo,
            productos: productos.to_vec(),
            mensaje: "Hola {nombre}".into(),
            datos: Vec::new(),
        }
    }

    fn contexto() -> ContextoDelMensaje {
        ContextoDelMensaje {
            anticipo: 5_000,
            hoy: date(2026, 12, 9),
            quien_envia: "ANA MARÍA".into(),
            empresa: "Tienda de Ana".into(),
            transportadora: None,
            oficina: None,
            precios: Vec::new(),
        }
    }

    /// Los productos del catálogo: la crema y el sérum.
    const CREMA: i64 = 5;
    const SERUM: i64 = 7;
    /// Un pedido con la crema y un producto que no está en el catálogo.
    const CON_CREMA: &[i64] = &[CREMA];

    #[test]
    fn primero_las_del_producto_y_nunca_las_de_otro_producto() {
        let plantillas = [
            plantilla(1, None, None, &[]),
            plantilla(2, None, None, &[SERUM, CREMA]),
            plantilla(3, None, None, &[SERUM]),
        ];
        let ids: Vec<i64> = para_el_pedido(&plantillas, CON_CREMA)
            .iter()
            .map(|p| p.id)
            .collect();
        assert_eq!(
            ids,
            [2, 1],
            "la de varios productos sirve si el pedido lleva uno de ellos"
        );
        let sin_catalogo: Vec<i64> = para_el_pedido(&plantillas, &[]).iter().map(|p| p.id).collect();
        assert_eq!(
            sin_catalogo,
            [1],
            "sin productos del catálogo, solo las generales"
        );
    }

    #[test]
    fn la_del_aviso_se_elige_sola_si_queda_una() {
        let plantillas = [
            plantilla(1, Some(1), None, &[]),
            plantilla(2, Some(2), None, &[]),
            plantilla(3, None, None, &[]),
        ];
        assert_eq!(sugerida(&plantillas, CON_CREMA, 1, false).map(|p| p.id), Some(1));
        assert_eq!(sugerida(&plantillas, CON_CREMA, 2, true).map(|p| p.id), Some(2));
        // Dos para el mismo aviso: elige la persona.
        let dos = [plantilla(1, Some(1), None, &[]), plantilla(4, Some(1), None, &[])];
        assert_eq!(sugerida(&dos, CON_CREMA, 1, false), None);
        assert_eq!(
            sugerida(&plantillas[2..], CON_CREMA, 1, false),
            None,
            "ninguna del aviso"
        );
    }

    #[test]
    fn con_anticipo_prefiere_la_de_anticipo_y_sin_anticipo_la_otra() {
        let plantillas = [
            plantilla(1, Some(1), Some(true), &[]),
            plantilla(2, Some(1), Some(false), &[]),
            plantilla(3, Some(1), None, &[]),
        ];
        assert_eq!(sugerida(&plantillas, CON_CREMA, 1, true).map(|p| p.id), Some(1));
        assert_eq!(sugerida(&plantillas, CON_CREMA, 1, false).map(|p| p.id), Some(2));
        // Sin una hecha para el caso, sirve la que no dice; la del caso contrario nunca.
        assert_eq!(
            sugerida(&plantillas[1..], CON_CREMA, 1, true).map(|p| p.id),
            Some(3)
        );
        assert_eq!(sugerida(&plantillas[..1], CON_CREMA, 1, false), None);
    }

    #[test]
    fn mejor_la_del_producto_que_la_general() {
        let plantillas = [
            plantilla(1, Some(1), None, &[]),
            plantilla(2, Some(1), None, &[CREMA]),
        ];
        assert_eq!(sugerida(&plantillas, CON_CREMA, 1, false).map(|p| p.id), Some(2));
        assert_eq!(sugerida(&plantillas, &[SERUM], 1, false).map(|p| p.id), Some(1));
    }

    #[test]
    fn un_celular_con_el_prefijo_de_otro_pais_va_tal_cual() {
        assert_eq!(
            numero_con_prefijo("+58 412-123 4567").as_deref(),
            Some("584121234567")
        );
        assert_eq!(
            numero_con_prefijo("0058 4121234567").as_deref(),
            Some("584121234567")
        );
        assert_eq!(
            numero_con_prefijo("+1 (917) 555-0100").as_deref(),
            Some("19175550100")
        );
        // Incompleto (le falta un dígito), sin número o demasiado largo: sin enlace.
        assert_eq!(numero_con_prefijo("312 345 678"), None);
        assert_eq!(numero_con_prefijo(""), None);
        assert_eq!(numero_con_prefijo("1234567890123456"), None);
    }

    #[test]
    fn variables_del_pedido() {
        let mut p = pedido(1, date(2026, 12, 4));
        p.nombre_cliente = "LAURA DE LA CRUZ".into();
        p.total = 104_000;
        p.lineas.push(crate::dominio::Linea {
            producto: None,
            nombre: " Serum ".into(),
            cantidad: 1,
        });
        let v: std::collections::HashMap<_, _> = variables(&p, &contexto()).into_iter().collect();
        assert_eq!(v["nombre"], "Laura");
        assert_eq!(v["nombre_completo"], "Laura de la Cruz");
        assert_eq!(v["celular"], "300 111 2233");
        assert_eq!(v["producto"], "Crema facial, Serum");
        assert_eq!(v["detalle"], "2 x Crema facial + 1 x Serum");
        assert_eq!(v["cantidad"], "3");
        assert_eq!(v["valor"], "$104.000");
        assert_eq!(v["anticipo"], "$5.000");
        assert_eq!(v["resto"], "$99.000");
        assert_eq!(v["pedido"], "70001");
        assert_eq!(v["fecha"], "4 de diciembre");
        assert_eq!(v["ciudad"], "MEDELLÍN");
        // Sin transportadora del catálogo: la de Dropi tal cual, y sin guía no hay rastreo.
        assert_eq!(v["transportadora"], "COORDINADORA");
        assert_eq!(v["guia"], "");
        assert_eq!(v["rastreo"], "");
        // Sin tienda en el pedido, la de la empresa.
        assert_eq!(v["tienda"], "Tienda de Ana");
        assert_eq!(v["mi_nombre"], "Ana");
        assert_eq!(v["precios"], "", "sin precios en el catálogo");
        assert_eq!(v["precio_1"], "");
        // Cada clave es de las variables de las plantillas y están todas.
        let claves: Vec<&str> = notificaciones::api::VARIABLES.iter().map(|v| v.clave).collect();
        let mut rellenas: Vec<&str> = v.keys().copied().collect();
        rellenas.sort_unstable();
        let mut esperadas = claves.clone();
        esperadas.sort_unstable();
        assert_eq!(rellenas, esperadas);
    }

    /// Los precios de hoy de la crema (5) y el sérum (7).
    fn precios_de_crema_y_serum() -> HashMap<i64, Vec<(u32, i64)>> {
        HashMap::from([
            (5, vec![(1, 59_000), (2, 99_000), (3, 129_000)]),
            (7, vec![(1, 45_000), (2, 90_000)]),
        ])
    }

    fn linea(producto: Option<i64>, nombre: &str) -> crate::dominio::Linea {
        crate::dominio::Linea {
            producto,
            nombre: nombre.into(),
            cantidad: 1,
        }
    }

    #[test]
    fn los_precios_por_cantidad_van_uno_por_linea_con_lo_que_se_ahorra() {
        let crema = PreciosDelProducto {
            producto: 5,
            nombre: "Crema facial".into(),
            precios: vec![(1, 59_000), (2, 99_000), (3, 129_000)],
        };
        assert_eq!(
            lista_de_precios([&crema], "COP"),
            "• 1 unidad: $59.000\n• 2 unidades: $99.000 (ahorras $19.000)\n• 3 unidades: $129.000 (ahorras $48.000)"
        );
        // Sin precio de una unidad no hay con qué comparar, y un combo que no sale más barato no dice que se ahorra.
        let sin_una = PreciosDelProducto {
            precios: vec![(2, 99_000), (3, 150_000)],
            ..crema.clone()
        };
        assert_eq!(
            lista_de_precios([&sin_una], "COP"),
            "• 2 unidades: $99.000\n• 3 unidades: $150.000"
        );
        let serum = PreciosDelProducto {
            producto: 7,
            nombre: "Sérum".into(),
            precios: vec![(1, 45_000), (2, 90_000)],
        };
        assert_eq!(
            lista_de_precios([&serum], "COP"),
            "• 1 unidad: $45.000\n• 2 unidades: $90.000"
        );
        // Con varios productos, cada lista bajo su nombre.
        assert_eq!(
            lista_de_precios([&crema, &serum], "COP"),
            "*Crema facial*\n• 1 unidad: $59.000\n• 2 unidades: $99.000 (ahorras $19.000)\n\
             • 3 unidades: $129.000 (ahorras $48.000)\n\n*Sérum*\n• 1 unidad: $45.000\n• 2 unidades: $90.000"
        );
        // En quetzales, con centavos.
        let en_guatemala = PreciosDelProducto {
            precios: vec![(1, 22_950), (2, 39_900)],
            ..crema.clone()
        };
        assert_eq!(
            lista_de_precios([&en_guatemala], "GTQ"),
            "• 1 unidad: Q229.50\n• 2 unidades: Q399.00 (ahorras Q60.00)"
        );
        // Sin precios no queda nada, ni el nombre del producto.
        let sin_precios = PreciosDelProducto {
            precios: Vec::new(),
            ..serum
        };
        assert_eq!(lista_de_precios([&sin_precios], "COP"), "");
        assert_eq!(
            lista_de_precios([&crema, &sin_precios], "COP"),
            lista_de_precios([&crema], "COP")
        );
        assert_eq!(lista_de_precios(std::iter::empty(), "COP"), "");
    }

    #[test]
    fn los_precios_del_pedido_van_en_el_orden_de_sus_lineas_y_sin_repetir() {
        let mut p = pedido(1, date(2026, 12, 4));
        p.lineas = vec![
            linea(Some(7), " Sérum "),
            linea(None, "Gorra"),
            linea(Some(5), "Crema facial"),
            linea(Some(7), "Sérum grande"),
            linea(Some(9), "Sin precios"),
        ];
        let lista = precios_del_pedido(&p, &precios_de_crema_y_serum());
        let productos: Vec<(i64, &str)> = lista.iter().map(|x| (x.producto, x.nombre.as_str())).collect();
        assert_eq!(productos, [(7, "Sérum"), (5, "Crema facial")]);
        assert_eq!(lista[1].precios, [(1, 59_000), (2, 99_000), (3, 129_000)]);
    }

    /// El valor de una variable.
    fn valor<'a>(valores: &'a [(&str, String)], clave: &str) -> &'a str {
        valores
            .iter()
            .find(|(k, _)| *k == clave)
            .map(|(_, v)| v.as_str())
            .unwrap()
    }

    #[test]
    fn cada_precio_por_cantidad_es_del_primer_producto_con_precios() {
        // El sérum va primero en el pedido: los precios sueltos son los suyos (todos del mismo producto).
        let mut p = pedido(1, date(2026, 12, 4));
        p.lineas = vec![
            linea(None, "Gorra"),
            linea(Some(7), "Sérum"),
            linea(Some(5), "Crema facial"),
        ];
        let mut c = contexto();
        c.precios = precios_del_pedido(&p, &precios_de_crema_y_serum());
        let valores = variables(&p, &c);
        assert_eq!(valor(&valores, "precio_1"), "$45.000");
        assert_eq!(valor(&valores, "precio_2"), "$90.000");
        assert_eq!(valor(&valores, "precio_3"), "", "el sérum no tiene precio de 3");
        assert_eq!(valor(&valores, "precio_20"), "");
        // Sin precios, todos vacíos.
        let v = variables(&p, &contexto());
        assert!(PRECIO_DE.iter().all(|clave| valor(&v, clave).is_empty()));
        // En quetzales.
        let mut en_guatemala = p.clone();
        en_guatemala.moneda = "GTQ".into();
        assert_eq!(valor(&variables(&en_guatemala, &c), "precio_2"), "Q900.00");
    }

    #[test]
    fn en_una_plantilla_de_productos_los_precios_son_solo_los_suyos() {
        let mut p = pedido(1, date(2026, 12, 4));
        p.lineas.push(linea(Some(7), "Sérum"));
        let mut c = contexto();
        c.precios = precios_del_pedido(&p, &precios_de_crema_y_serum());
        let valores = variables(&p, &c);
        // La general lleva los de los dos productos, cada uno con su nombre, y los sueltos de la crema (la primera).
        let mut general = plantilla(1, None, None, &[]);
        general.mensaje = "Promociones:\n{precios}".into();
        assert!(matches!(
            variables_de(&general, &p, &c, &valores),
            Cow::Borrowed(_)
        ));
        assert!(valor(&valores, "precios").starts_with("*Crema facial*\n• 1 unidad: $59.000\n"));
        assert!(
            valor(&valores, "precios").ends_with("\n\n*Sérum*\n• 1 unidad: $45.000\n• 2 unidades: $90.000")
        );
        assert_eq!(valor(&valores, "precio_3"), "$129.000");
        // La del sérum (y de otro producto que el pedido no lleva): sus precios sueltos y su lista, sin nombre.
        let mut de_serum = plantilla(2, None, None, &[7, 8]);
        de_serum.mensaje = "1 por {precio_1}, 2 por {precio_2}".into();
        let suyos = variables_de(&de_serum, &p, &c, &valores);
        assert_eq!(valor(&suyos, "precio_1"), "$45.000");
        assert_eq!(valor(&suyos, "precio_2"), "$90.000");
        assert_eq!(valor(&suyos, "precio_3"), "");
        assert_eq!(
            valor(&suyos, "precios"),
            "• 1 unidad: $45.000\n• 2 unidades: $90.000"
        );
        // Las demás variables no cambian; y si no escribe precios, se usan los mismos valores.
        let sin_precios = |v: &[(&'static str, String)]| -> Vec<(&'static str, String)> {
            v.iter()
                .filter(|(clave, _)| !clave.starts_with("precio"))
                .cloned()
                .collect()
        };
        assert_eq!(sin_precios(&suyos), sin_precios(&valores));
        let no_los_escribe = plantilla(3, None, None, &[7]);
        assert!(matches!(
            variables_de(&no_los_escribe, &p, &c, &valores),
            Cow::Borrowed(_)
        ));
    }

    #[test]
    fn la_novedad_sale_solo_en_novedad_y_la_oficina_es_la_elegida() {
        let mut p = pedido(1, date(2026, 12, 4));
        p.novedad = Some(" No contesta Cliente ".into());
        let v: std::collections::HashMap<_, _> = variables(&p, &contexto()).into_iter().collect();
        assert_eq!(v["novedad"], "", "fuera de novedad no se dice");
        assert_eq!(v["oficina"], "");
        p.grupo = crate::dominio::pedido::NOVEDAD.into();
        let mut c = contexto();
        c.oficina = Some("Carrera 50 # 50-10".into());
        let v: std::collections::HashMap<_, _> = variables(&p, &c).into_iter().collect();
        assert_eq!(v["novedad"], "No contesta Cliente");
        assert_eq!(v["oficina"], "Carrera 50 # 50-10");
    }

    #[test]
    fn sin_avisos_se_abre_sola_la_unica_o_la_unica_del_producto() {
        let general = plantilla(1, None, None, &[]);
        let de_crema = plantilla(2, None, None, &[CREMA]);
        let otra_general = plantilla(3, None, None, &[]);
        let productos = [CREMA];
        assert_eq!(
            unica(std::slice::from_ref(&general), &productos).map(|p| p.id),
            Some(1)
        );
        assert_eq!(
            unica(
                &[general.clone(), de_crema.clone(), otra_general.clone()],
                &productos
            )
            .map(|p| p.id),
            Some(2),
            "la única del producto gana a las generales"
        );
        assert_eq!(
            unica(&[general, otra_general], &productos),
            None,
            "dos generales: elige la persona"
        );
        assert_eq!(unica(&[], &productos), None);
    }

    #[test]
    fn la_transportadora_del_catalogo_da_el_nombre_y_el_rastreo() {
        let mut p = pedido(1, date(2025, 12, 30));
        p.guia = Some(" 240012345678 ".into());
        p.tienda = Some("Belleza Natural".into());
        let mut c = contexto();
        c.transportadora = Some(Transportadora {
            nombre: "Coordinadora".into(),
            url_rastreo: Some("https://rastreo.ejemplo.co/?guia={guia}".into()),
        });
        let v: std::collections::HashMap<_, _> = variables(&p, &c).into_iter().collect();
        assert_eq!(v["transportadora"], "Coordinadora");
        assert_eq!(v["guia"], "240012345678");
        assert_eq!(v["rastreo"], "https://rastreo.ejemplo.co/?guia=240012345678");
        assert_eq!(v["tienda"], "Belleza Natural");
        assert_eq!(
            v["fecha"], "30 de diciembre de 2025",
            "con el año si no es el de hoy"
        );
        // Una guía con otros caracteres no arma un enlace.
        p.guia = Some("12 34&x=1".into());
        let v: std::collections::HashMap<_, _> = variables(&p, &c).into_iter().collect();
        assert_eq!(v["rastreo"], "");
        assert_eq!(v["guia"], "12 34&x=1");
    }

    #[test]
    fn dinero_en_pesos_y_en_otras_monedas() {
        assert_eq!(dinero(0, "COP"), "$0");
        assert_eq!(dinero(999, "COP"), "$999");
        assert_eq!(dinero(1_234_567, "COP"), "$1.234.567");
        assert_eq!(dinero(15_050, "GTQ"), "Q150.50");
        assert_eq!(dinero(22_900, "GTQ"), "Q229.00");
        assert_eq!(dinero(123_456_789, "GTQ"), "Q1,234,567.89");
        assert_eq!(dinero(-5, "GTQ"), "-Q0.05");
        assert_eq!(dinero(15_050, "USD"), "USD 150.50");
    }
}
