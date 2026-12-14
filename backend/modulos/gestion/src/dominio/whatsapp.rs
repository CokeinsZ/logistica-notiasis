//! WhatsApp de un pedido (NOT-02, NOT-03 y NOT-10): qué plantillas sirven para él, cuál se elige sola al guardar
//! un aviso y con qué datos se rellenan. Las plantillas las guarda `notificaciones`; aquí llegan ya leídas.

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
    vec![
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
    ]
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
        // Cada clave es de las variables de las plantillas y están todas.
        let claves: Vec<&str> = notificaciones::api::VARIABLES.iter().map(|v| v.clave).collect();
        let mut rellenas: Vec<&str> = v.keys().copied().collect();
        rellenas.sort_unstable();
        let mut esperadas = claves.clone();
        esperadas.sort_unstable();
        assert_eq!(rellenas, esperadas);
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
