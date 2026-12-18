//! Plantillas de WhatsApp (NOT-01): un mensaje con variables (`{nombre}`, `{valor}`…) que se rellena con los
//! datos de un pedido. Cada una puede ser para el aviso 1 o el 2, con o sin anticipo y para unos productos del
//! catálogo (NOT-03 elige con eso la que se abre sola).
//!
//! NOT-10 · Además, los datos del pedido que salen marcados al abrirla: van uno por línea donde el mensaje dice
//! `{datos}` (o al final), y quien envía el mensaje marca o desmarca los que quiera antes de abrir WhatsApp.
//!
//! GES-18 y GES-19 · Cada plantilla es de un proceso ([`Contexto`]): confirmar, una novedad o un pedido en oficina.
//! Las de oficina también pueden ser del aviso 1 o el 2 (los recordatorios) y llevar `{oficina}`; las de novedades,
//! `{novedad}`.
//!
//! NOT-11 · Los precios por cantidad (combos) del producto del pedido: `{precio_1}` a `{precio_20}`, cada uno
//! donde se quiera, y `{precios}`, la lista de todos.

use nucleo::ErrorDeCampo;
use nucleo::texto::{obligatorio, parrafos};

/// Cuántas plantillas puede tener una empresa.
pub(crate) const PLANTILLAS_POR_EMPRESA: u32 = 60;
/// Para cuántos productos del catálogo puede ser una plantilla.
pub(crate) const PRODUCTOS_POR_PLANTILLA: usize = 100;
const LARGO_MENSAJE: usize = 1_500;

/// La variable especial: el lugar de los datos marcados, uno por línea.
pub const DATOS: &str = "datos";

/// Para qué proceso es una plantilla (`notificaciones.contexto`; `general` queda sin uso).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Contexto {
    /// Confirmar un pedido pendiente (Mi día).
    #[default]
    Confirmacion,
    /// GES-18 · Una novedad de la transportadora.
    Novedad,
    /// GES-19 · Un pedido que espera en una oficina.
    Oficina,
}

impl Contexto {
    pub const TODOS: [Self; 3] = [Self::Confirmacion, Self::Novedad, Self::Oficina];

    pub const fn clave(self) -> &'static str {
        match self {
            Self::Confirmacion => "confirmacion",
            Self::Novedad => "novedad",
            Self::Oficina => "oficina",
        }
    }

    pub fn desde_clave(clave: &str) -> Option<Self> {
        Self::TODOS.into_iter().find(|c| c.clave() == clave)
    }
}

/// De qué es una variable: ordena la lista en la pantalla de plantillas y en el WhatsApp.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grupo {
    Pedido,
    Cliente,
    Envio,
    Tienda,
    /// NOT-11 · Los precios por cantidad del producto.
    Precios,
}

impl Grupo {
    pub const fn clave(self) -> &'static str {
        match self {
            Self::Pedido => "pedido",
            Self::Cliente => "cliente",
            Self::Envio => "envio",
            Self::Tienda => "tienda",
            Self::Precios => "precios",
        }
    }
}

/// Una variable que se puede escribir en un mensaje como `{clave}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Variable {
    pub clave: &'static str,
    pub descripcion: &'static str,
    /// Para la vista previa.
    pub ejemplo: &'static str,
    pub grupo: Grupo,
    /// El título con que va en `{datos}` («*Dirección:* …»). `None`: no va en `{datos}` (p. ej. el primer
    /// nombre, que se escribe dentro de una frase).
    pub etiqueta: Option<&'static str>,
    /// Solo va en las plantillas de ese proceso (`{oficina}`, `{novedad}`); `None`: en todas.
    pub solo_en: Option<Contexto>,
}

impl Variable {
    /// Se puede usar en una plantilla de ese proceso.
    pub fn va_en(&self, contexto: Contexto) -> bool {
        self.solo_en.is_none_or(|solo| solo == contexto)
    }
}

const fn variable(
    clave: &'static str,
    descripcion: &'static str,
    ejemplo: &'static str,
    grupo: Grupo,
    etiqueta: Option<&'static str>,
) -> Variable {
    Variable {
        clave,
        descripcion,
        ejemplo,
        grupo,
        etiqueta,
        solo_en: None,
    }
}

const fn variable_de(contexto: Contexto, v: Variable) -> Variable {
    Variable {
        solo_en: Some(contexto),
        ..v
    }
}

/// NOT-11 · El precio de una cantidad (de 2 a 20 unidades: las que admite `productos.precio`).
macro_rules! precio_de {
    ($cantidad:literal, $ejemplo:literal) => {
        variable(
            concat!("precio_", $cantidad),
            concat!(
                "Precio de ",
                $cantidad,
                " unidades (el combo) del producto del pedido"
            ),
            $ejemplo,
            Grupo::Precios,
            None,
        )
    };
}

/// Hasta cuántas unidades hay variable de precio (`{precio_20}`).
pub const CANTIDADES_CON_PRECIO: u32 = 20;

/// Las variables de los mensajes: las 11 del sistema anterior y las del pedido, el cliente, el envío y la tienda
/// que se agregaron (con las de novedades y oficina), y los precios por cantidad (NOT-11). `gestion` las rellena
/// con los datos del pedido. Este orden es el de las líneas de `{datos}`.
pub const VARIABLES: [Variable; 42] = [
    variable(
        "pedido",
        "Número del pedido en Dropi",
        "81234567",
        Grupo::Pedido,
        Some("Pedido"),
    ),
    variable(
        "fecha",
        "Día del pedido",
        "4 de diciembre",
        Grupo::Pedido,
        Some("Fecha"),
    ),
    variable(
        "producto",
        "Productos, sin la cantidad",
        "Crema facial",
        Grupo::Pedido,
        None,
    ),
    variable(
        "detalle",
        "Productos con su cantidad",
        "2 x Crema facial",
        Grupo::Pedido,
        Some("Productos"),
    ),
    variable(
        "cantidad",
        "Unidades del pedido",
        "2",
        Grupo::Pedido,
        Some("Unidades"),
    ),
    variable(
        "valor",
        "Total del pedido",
        "$99.000",
        Grupo::Pedido,
        Some("Valor"),
    ),
    variable(
        "anticipo",
        "Anticipo: el registrado o el de los ajustes",
        "$5.000",
        Grupo::Pedido,
        Some("Anticipo"),
    ),
    variable(
        "resto",
        "Total menos el anticipo",
        "$94.000",
        Grupo::Pedido,
        Some("Saldo al recibir"),
    ),
    variable(
        "nombre",
        "Primer nombre del cliente",
        "Laura",
        Grupo::Cliente,
        None,
    ),
    variable(
        "nombre_completo",
        "Nombre y apellidos del cliente",
        "Laura Gómez",
        Grupo::Cliente,
        Some("Nombre"),
    ),
    variable(
        "celular",
        "Celular del cliente, como llegó en el pedido",
        "300 111 2233",
        Grupo::Cliente,
        Some("Celular"),
    ),
    variable(
        "direccion",
        "Dirección",
        "Calle 10 # 20-30",
        Grupo::Envio,
        Some("Dirección"),
    ),
    variable("ciudad", "Ciudad", "MEDELLÍN", Grupo::Envio, Some("Ciudad")),
    variable(
        "departamento",
        "Departamento",
        "ANTIOQUIA",
        Grupo::Envio,
        Some("Departamento"),
    ),
    variable(
        "transportadora",
        "Transportadora",
        "Coordinadora",
        Grupo::Envio,
        Some("Transportadora"),
    ),
    variable(
        "guia",
        "Número de guía (cuando Dropi la genera)",
        "240012345678",
        Grupo::Envio,
        Some("Guía"),
    ),
    variable(
        "rastreo",
        "Enlace para seguir el envío (si hay guía y la transportadora tiene página de rastreo)",
        "https://www.coordinadora.com/rastreo/?guia=240012345678",
        Grupo::Envio,
        Some("Rastreo"),
    ),
    variable_de(
        Contexto::Novedad,
        variable(
            "novedad",
            "Lo que reportó la transportadora en la novedad",
            "No contesta Cliente",
            Grupo::Envio,
            Some("Novedad"),
        ),
    ),
    variable_de(
        Contexto::Oficina,
        variable(
            "oficina",
            "Dirección de la oficina donde reclamarlo (la que se elige al abrir el WhatsApp)",
            "Carrera 50 # 50-10, Medellín",
            Grupo::Envio,
            Some("Oficina"),
        ),
    ),
    variable(
        "tienda",
        "Nombre de la tienda en Dropi (o el de la empresa)",
        "Mi Tienda",
        Grupo::Tienda,
        None,
    ),
    variable(
        "mi_nombre",
        "Primer nombre de quien envía el mensaje",
        "Ana",
        Grupo::Tienda,
        None,
    ),
    // NOT-11 · Los de hoy en el catálogo: con varios productos, los del primero del pedido que tiene precios.
    variable(
        "precio_1",
        "Precio de 1 unidad del producto del pedido",
        "$59.000",
        Grupo::Precios,
        None,
    ),
    precio_de!(2, "$99.000"),
    precio_de!(3, "$129.000"),
    precio_de!(4, "$159.000"),
    precio_de!(5, "$189.000"),
    precio_de!(6, "$219.000"),
    precio_de!(7, "$249.000"),
    precio_de!(8, "$279.000"),
    precio_de!(9, "$309.000"),
    precio_de!(10, "$339.000"),
    precio_de!(11, "$369.000"),
    precio_de!(12, "$399.000"),
    precio_de!(13, "$429.000"),
    precio_de!(14, "$459.000"),
    precio_de!(15, "$489.000"),
    precio_de!(16, "$519.000"),
    precio_de!(17, "$549.000"),
    precio_de!(18, "$579.000"),
    precio_de!(19, "$609.000"),
    precio_de!(20, "$639.000"),
    // Varias líneas: no va en `{datos}`.
    variable(
        "precios",
        "Todos los precios por cantidad del producto del pedido (de cada uno, si son varios), uno por línea y con lo \
         que se ahorra",
        "• 1 unidad: $59.000\n• 2 unidades: $99.000 (ahorras $19.000)\n• 3 unidades: $129.000 (ahorras $48.000)",
        Grupo::Precios,
        None,
    ),
];

/// Las variables que pueden ir en `{datos}`, en su orden.
pub fn de_datos() -> impl Iterator<Item = &'static Variable> {
    VARIABLES.iter().filter(|v| v.etiqueta.is_some())
}

/// Una línea de `{datos}`: el título en negrilla de WhatsApp y el valor («*Dirección:* Calle 10 # 20-30»).
pub fn linea_de_dato(etiqueta: &str, valor: &str) -> String {
    format!("*{etiqueta}:* {valor}")
}

/// Las palabras entre llaves de un mensaje (`{nombre}`), en orden y con repetidas: lo que el relleno
/// intenta cambiar. Cada una con su posición (inicio de la llave y fin, sin incluir).
fn variables_escritas(mensaje: &str) -> Vec<(usize, usize, &str)> {
    let mut encontradas = Vec::new();
    let mut desde = 0;
    while let Some(inicio) = mensaje[desde..].find('{').map(|i| desde + i) {
        let despues = &mensaje[inicio + 1..];
        let largo = despues
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(despues.len());
        if largo > 0 && despues[largo..].starts_with('}') {
            encontradas.push((inicio, inicio + largo + 2, &despues[..largo]));
            desde = inicio + largo + 2;
        } else {
            desde = inicio + 1;
        }
    }
    encontradas
}

/// Cambia cada `{variable}` conocida por su valor. Las desconocidas quedan como están (como en el sistema
/// anterior: un mensaje viejo no se daña), y también `{datos}`, que se cambia al [`componer`].
pub fn rellenar(mensaje: &str, valores: &[(&str, String)]) -> String {
    let mut salida = String::with_capacity(mensaje.len() + 64);
    let mut copiado = 0;
    for (inicio, fin, clave) in variables_escritas(mensaje) {
        if let Some((_, valor)) = valores.iter().find(|(k, _)| *k == clave) {
            salida.push_str(&mensaje[copiado..inicio]);
            salida.push_str(valor);
            copiado = fin;
        }
    }
    salida.push_str(&mensaje[copiado..]);
    salida
}

/// El mensaje final: las líneas de los datos marcados donde dice `{datos}` o, si no lo dice, al final después
/// de una línea en blanco. Sin datos, `{datos}` desaparece; nunca quedan más de una línea en blanco seguida.
/// El frontend hace lo mismo al marcar y desmarcar (`componer` en `notificaciones/consultas.ts`).
pub fn componer(texto: &str, lineas: &[String]) -> String {
    let bloque = lineas.join("\n");
    let marca = format!("{{{DATOS}}}");
    let compuesto = if texto.contains(&marca) {
        texto.replacen(&marca, &bloque, 1)
    } else if bloque.is_empty() {
        texto.to_owned()
    } else if texto.trim().is_empty() {
        bloque
    } else {
        format!("{}\n\n{bloque}", texto.trim_end())
    };
    let mut salida = String::with_capacity(compuesto.len());
    let mut en_blanco = 0;
    for linea in compuesto.split('\n') {
        let linea = linea.trim_end();
        en_blanco = if linea.is_empty() { en_blanco + 1 } else { 0 };
        if en_blanco <= 1 {
            salida.push_str(linea);
            salida.push('\n');
        }
    }
    salida.trim().to_owned()
}

/// El mensaje con los ejemplos de las variables y de los datos marcados (la vista previa de la pantalla de
/// plantillas).
pub(crate) fn vista_previa(mensaje: &str, datos: &[String]) -> String {
    let ejemplos: Vec<(&str, String)> = VARIABLES
        .iter()
        .map(|v| (v.clave, v.ejemplo.to_owned()))
        .collect();
    let lineas: Vec<String> = de_datos()
        .filter(|v| datos.iter().any(|d| d == v.clave))
        .map(|v| linea_de_dato(v.etiqueta.unwrap_or(v.clave), v.ejemplo))
        .collect();
    componer(&rellenar(mensaje, &ejemplos), &lineas)
}

/// Una plantilla por guardar, ya validada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DatosPlantilla {
    pub(crate) nombre: String,
    pub(crate) contexto: Contexto,
    /// Para el aviso 1 o el 2; `None`, para cualquier momento.
    pub(crate) para_aviso: Option<u8>,
    /// `Some(true)`: solo si se espera anticipo; `Some(false)`: solo si no; `None`: en los dos casos.
    pub(crate) con_anticipo: Option<bool>,
    /// Los productos del catálogo (IDs, de menor a mayor y sin repetir) para cuyos pedidos sale; vacío, para todos.
    pub(crate) productos: Vec<i64>,
    pub(crate) mensaje: String,
    /// Los datos que salen marcados para `{datos}` (claves de [`VARIABLES`] con etiqueta), en su orden.
    pub(crate) datos: Vec<String>,
    pub(crate) activa: bool,
    /// Las de menor orden salen primero.
    pub(crate) orden: i16,
}

/// Lo que llega para guardar una plantilla, sin validar.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PlantillaEscrita<'a> {
    pub(crate) nombre: &'a str,
    pub(crate) contexto: Contexto,
    pub(crate) para_aviso: Option<u8>,
    pub(crate) con_anticipo: Option<bool>,
    pub(crate) productos: &'a [i64],
    pub(crate) mensaje: &'a str,
    pub(crate) datos: &'a [String],
    pub(crate) activa: bool,
    pub(crate) orden: i16,
}

impl DatosPlantilla {
    /// Todos los errores juntos, por campo. Una variable mal escrita (`{nombr}`) no pasa: el cliente la
    /// recibiría tal cual.
    pub(crate) fn nuevos(p: PlantillaEscrita<'_>) -> Result<Self, Vec<ErrorDeCampo>> {
        let mut errores = Vec::new();
        let nombre = obligatorio("nombre", p.nombre, 2..=60, "El nombre va de 2 a 60 caracteres.")
            .map_err(|e| errores.push(e))
            .unwrap_or_default();
        if p.para_aviso.is_some_and(|aviso| !(1..=2).contains(&aviso)) {
            errores.push(ErrorDeCampo::nuevo("para_aviso", "El aviso es el 1 o el 2."));
        } else if p.para_aviso.is_some() && p.contexto == Contexto::Novedad {
            errores.push(ErrorDeCampo::nuevo(
                "para_aviso",
                "Las de novedades no son de un aviso: los avisos son de confirmación y de oficina.",
            ));
        }
        if p.con_anticipo.is_some() && p.contexto != Contexto::Confirmacion {
            errores.push(ErrorDeCampo::nuevo(
                "con_anticipo",
                "Solo las de confirmación van con o sin anticipo.",
            ));
        }
        let mut productos = p.productos.to_vec();
        productos.sort_unstable();
        productos.dedup();
        if productos.iter().any(|id| *id <= 0) {
            errores.push(ErrorDeCampo::nuevo("productos", "Elige productos del catálogo."));
        } else if productos.len() > PRODUCTOS_POR_PLANTILLA {
            errores.push(ErrorDeCampo::nuevo(
                "productos",
                format!("Elige hasta {PRODUCTOS_POR_PLANTILLA} productos."),
            ));
        }
        let mensaje = parrafos(
            "mensaje",
            Some(p.mensaje),
            LARGO_MENSAJE,
            "El mensaje va hasta 1.500 caracteres.",
        )
        .map_err(|e| errores.push(e))
        .ok()
        .flatten();
        let datos = Self::datos(p.datos, p.contexto)
            .map_err(|e| errores.push(e))
            .unwrap_or_default();
        let mensaje = match mensaje {
            Some(m) => m,
            // Solo los datos marcados también es un mensaje.
            None if !datos.is_empty() && !errores.iter().any(|e| e.campo == "mensaje") => {
                format!("{{{DATOS}}}")
            }
            None => {
                if !errores.iter().any(|e| e.campo == "mensaje") {
                    errores.push(ErrorDeCampo::nuevo(
                        "mensaje",
                        "Escribe el mensaje o marca los datos que lleva.",
                    ));
                }
                String::new()
            }
        };
        let escritas = variables_escritas(&mensaje);
        let desconocidas: Vec<String> = escritas
            .iter()
            .filter(|(_, _, clave)| *clave != DATOS && !VARIABLES.iter().any(|v| v.clave == *clave))
            .map(|(_, _, clave)| format!("{{{clave}}}"))
            .collect();
        if !desconocidas.is_empty() {
            errores.push(ErrorDeCampo::nuevo(
                "mensaje",
                format!(
                    "No existe {}: usa las variables de la lista.",
                    desconocidas.join(", ")
                ),
            ));
        }
        let de_otro_proceso: Vec<String> = escritas
            .iter()
            .filter_map(|(_, _, clave)| VARIABLES.iter().find(|v| v.clave == *clave))
            .filter(|v| !v.va_en(p.contexto))
            .map(|v| format!("{{{}}}", v.clave))
            .collect();
        if !de_otro_proceso.is_empty() {
            errores.push(ErrorDeCampo::nuevo(
                "mensaje",
                format!(
                    "{} no va en esta plantilla: es de las de {}.",
                    de_otro_proceso.join(", "),
                    if de_otro_proceso.iter().any(|v| v == "{oficina}") {
                        "oficina"
                    } else {
                        "novedades"
                    }
                ),
            ));
        }
        if escritas.iter().filter(|(_, _, clave)| *clave == DATOS).count() > 1 {
            errores.push(ErrorDeCampo::nuevo(
                "mensaje",
                format!("Escribe {{{DATOS}}} una sola vez."),
            ));
        }
        if !(0..=999).contains(&p.orden) {
            errores.push(ErrorDeCampo::nuevo("orden", "El orden va de 0 a 999."));
        }
        if !errores.is_empty() {
            return Err(errores);
        }
        Ok(Self {
            nombre,
            contexto: p.contexto,
            para_aviso: p.para_aviso,
            con_anticipo: p.con_anticipo,
            productos,
            mensaje,
            datos,
            activa: p.activa,
            orden: p.orden,
        })
    }

    /// Los datos marcados, sin repetir y en el orden de [`VARIABLES`]. Solo los que pueden ir en `{datos}` en una
    /// plantilla de ese proceso.
    fn datos(escritos: &[String], contexto: Contexto) -> Result<Vec<String>, ErrorDeCampo> {
        let malos: Vec<&str> = escritos
            .iter()
            .map(String::as_str)
            .filter(|d| !de_datos().any(|v| v.clave == *d && v.va_en(contexto)))
            .collect();
        if !malos.is_empty() {
            return Err(ErrorDeCampo::nuevo(
                "datos",
                format!("No se pueden marcar: {}.", malos.join(", ")),
            ));
        }
        Ok(de_datos()
            .filter(|v| escritos.iter().any(|d| d == v.clave))
            .map(|v| v.clave.to_owned())
            .collect())
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn escrita<'a>(mensaje: &'a str, datos: &'a [String]) -> PlantillaEscrita<'a> {
        PlantillaEscrita {
            nombre: "  Aviso 1   con anticipo ",
            contexto: Contexto::Confirmacion,
            para_aviso: Some(1),
            con_anticipo: Some(true),
            productos: &[9, 3, 9],
            mensaje,
            datos,
            activa: true,
            orden: 0,
        }
    }

    fn claves(claves: &[&str]) -> Vec<String> {
        claves.iter().map(|c| (*c).to_owned()).collect()
    }

    #[test]
    fn rellena_las_conocidas_y_deja_las_demas() {
        let valores = [("nombre", "Laura".to_owned()), ("valor", "$99.000".to_owned())];
        assert_eq!(
            rellenar("Hola {nombre}, son {valor}. {otra} {nombre", &valores),
            "Hola Laura, son $99.000. {otra} {nombre"
        );
        assert_eq!(rellenar("{nombre}{nombre}", &valores), "LauraLaura");
        assert_eq!(rellenar("{}{ nombre}{{nombre}}", &valores), "{}{ nombre}{Laura}");
        assert_eq!(rellenar("Sin variables 🙂", &valores), "Sin variables 🙂");
        assert_eq!(rellenar("Tu pedido:\n{datos}", &valores), "Tu pedido:\n{datos}");
    }

    #[test]
    fn las_claves_no_se_repiten_y_las_de_datos_tienen_etiqueta() {
        for (i, v) in VARIABLES.iter().enumerate() {
            assert!(
                VARIABLES[i + 1..].iter().all(|o| o.clave != v.clave),
                "{} repetida",
                v.clave
            );
            assert_ne!(v.clave, DATOS);
        }
        // Las 11 del sistema anterior siguen.
        for clave in [
            "nombre",
            "producto",
            "cantidad",
            "valor",
            "direccion",
            "ciudad",
            "departamento",
            "pedido",
            "transportadora",
            "anticipo",
            "resto",
        ] {
            assert!(VARIABLES.iter().any(|v| v.clave == clave), "{clave}");
        }
        assert_eq!(de_datos().count(), 17);
        // Las de varias líneas (los precios, NOT-11) no van en `{datos}`: cada dato es una línea.
        for v in VARIABLES.iter().filter(|v| v.ejemplo.contains('\n')) {
            assert_eq!(v.etiqueta, None, "{}", v.clave);
        }
        // NOT-11 · Un precio por cada cantidad que admite el catálogo, y la lista.
        let precios: Vec<&str> = VARIABLES
            .iter()
            .filter(|v| v.grupo == Grupo::Precios)
            .map(|v| v.clave)
            .collect();
        let mut esperados: Vec<String> = (1..=CANTIDADES_CON_PRECIO)
            .map(|n| format!("precio_{n}"))
            .collect();
        esperados.push("precios".into());
        assert_eq!(precios, esperados);
        assert_eq!(
            VARIABLES
                .iter()
                .find(|v| v.clave == "precio_2")
                .map(|v| v.descripcion),
            Some("Precio de 2 unidades (el combo) del producto del pedido")
        );
        let de_un_proceso: Vec<(&str, Option<Contexto>)> = VARIABLES
            .iter()
            .filter(|v| v.solo_en.is_some())
            .map(|v| (v.clave, v.solo_en))
            .collect();
        assert_eq!(
            de_un_proceso,
            [
                ("novedad", Some(Contexto::Novedad)),
                ("oficina", Some(Contexto::Oficina))
            ]
        );
    }

    #[test]
    fn los_datos_van_donde_dice_datos_o_al_final() {
        let lineas = vec![linea_de_dato("Valor", "$99.000"), linea_de_dato("Ciudad", "CALI")];
        assert_eq!(
            componer("Hola Laura, tu pedido:\n{datos}\n¿Lo confirmas?", &lineas),
            "Hola Laura, tu pedido:\n*Valor:* $99.000\n*Ciudad:* CALI\n¿Lo confirmas?"
        );
        assert_eq!(
            componer("Hola Laura  \n\n", &lineas),
            "Hola Laura\n\n*Valor:* $99.000\n*Ciudad:* CALI"
        );
        assert_eq!(componer("", &lineas), "*Valor:* $99.000\n*Ciudad:* CALI");
        // Sin datos marcados, {datos} desaparece sin dejar dos líneas en blanco seguidas.
        assert_eq!(
            componer("Hola\n\n{datos}\n\n¿Confirmas?", &[]),
            "Hola\n\n¿Confirmas?"
        );
        assert_eq!(componer("Hola {nombre}", &[]), "Hola {nombre}");
    }

    #[test]
    fn la_vista_previa_usa_los_ejemplos() {
        assert_eq!(
            vista_previa(
                "Hola {nombre}, tu {producto} llega a {ciudad}. Resto: {resto}",
                &[]
            ),
            "Hola Laura, tu Crema facial llega a MEDELLÍN. Resto: $94.000"
        );
        assert_eq!(
            vista_previa("Te escribe {mi_nombre}:\n{datos}", &claves(&["valor", "pedido"])),
            "Te escribe Ana:\n*Pedido:* 81234567\n*Valor:* $99.000"
        );
        // NOT-11 · Cada precio por cantidad donde se escriba, o todos, uno por línea.
        assert_eq!(
            vista_previa(
                "Lleva 1 por {precio_1} o 2 por solo {precio_2}. ¡3 por {precio_3}!",
                &[]
            ),
            "Lleva 1 por $59.000 o 2 por solo $99.000. ¡3 por $129.000!"
        );
        assert_eq!(
            vista_previa("Promociones de {producto}:\n{precios}\n¿Cuántas llevas?", &[]),
            "Promociones de Crema facial:\n• 1 unidad: $59.000\n• 2 unidades: $99.000 (ahorras $19.000)\n\
             • 3 unidades: $129.000 (ahorras $48.000)\n¿Cuántas llevas?"
        );
    }

    #[test]
    fn una_plantilla_valida_queda_limpia() {
        let datos = DatosPlantilla::nuevos(escrita("  Hola {nombre}  \n  Gracias  ", &[])).unwrap();
        assert_eq!(datos.nombre, "Aviso 1 con anticipo");
        assert_eq!(datos.productos, [3, 9], "de menor a mayor y sin repetir");
        assert_eq!(datos.mensaje, "Hola {nombre}\n  Gracias");
        assert!(datos.datos.is_empty());
    }

    #[test]
    fn los_productos_son_ids_del_catalogo_y_hasta_100() {
        let error = |productos: &[i64]| {
            let errores = DatosPlantilla::nuevos(PlantillaEscrita {
                productos,
                ..escrita("Hola", &[])
            })
            .unwrap_err();
            errores
                .iter()
                .find(|e| e.campo == "productos")
                .map(|e| e.mensaje.clone())
        };
        assert_eq!(error(&[4, 0]).as_deref(), Some("Elige productos del catálogo."));
        let muchos: Vec<i64> = (1..=101).collect();
        assert_eq!(error(&muchos).as_deref(), Some("Elige hasta 100 productos."));
        let sin = DatosPlantilla::nuevos(PlantillaEscrita {
            productos: &[],
            ..escrita("Hola", &[])
        })
        .unwrap();
        assert!(sin.productos.is_empty(), "sin productos: para todos");
    }

    #[test]
    fn los_datos_quedan_sin_repetir_y_en_su_orden() {
        let marcados = claves(&["guia", "valor", "pedido", "valor"]);
        let datos = DatosPlantilla::nuevos(escrita("Tu pedido:\n{datos}", &marcados)).unwrap();
        assert_eq!(datos.datos, ["pedido", "valor", "guia"]);
        // Solo con datos, sin texto: el mensaje es {datos}.
        let solo = DatosPlantilla::nuevos(escrita("  ", &marcados)).unwrap();
        assert_eq!(solo.mensaje, "{datos}");
    }

    #[test]
    fn un_dato_que_no_existe_o_no_va_en_datos_no_pasa() {
        let errores =
            DatosPlantilla::nuevos(escrita("Hola", &claves(&["valor", "nombre", "color"]))).unwrap_err();
        assert_eq!(errores.len(), 1);
        assert_eq!(errores[0].campo, "datos");
        assert_eq!(errores[0].mensaje, "No se pueden marcar: nombre, color.");
    }

    #[test]
    fn una_variable_mal_escrita_no_pasa() {
        let errores = DatosPlantilla::nuevos(escrita("Hola {nombr} y {Nombre}", &[])).unwrap_err();
        assert_eq!(errores.len(), 1);
        assert_eq!(errores[0].campo, "mensaje");
        assert_eq!(
            errores[0].mensaje,
            "No existe {nombr}, {Nombre}: usa las variables de la lista."
        );
        let dos = DatosPlantilla::nuevos(escrita("{datos} y {datos}", &[])).unwrap_err();
        assert_eq!(dos[0].mensaje, "Escribe {datos} una sola vez.");
    }

    #[test]
    fn todos_los_errores_juntos() {
        let larga = "x".repeat(LARGO_MENSAJE + 1);
        let mut p = escrita(&larga, &[]);
        p.nombre = "A";
        p.para_aviso = Some(3);
        p.orden = 1_000;
        let campos: Vec<String> = DatosPlantilla::nuevos(p)
            .unwrap_err()
            .into_iter()
            .map(|e| e.campo)
            .collect();
        assert_eq!(campos, ["nombre", "para_aviso", "mensaje", "orden"]);
        let vacia = DatosPlantilla::nuevos(escrita("   ", &[])).unwrap_err();
        assert_eq!(
            vacia[0].mensaje,
            "Escribe el mensaje o marca los datos que lleva."
        );
    }

    #[test]
    fn la_oficina_y_la_novedad_van_solo_en_sus_plantillas() {
        let datos = claves(&["oficina", "guia"]);
        let mut oficina = escrita("Hola {nombre}, tu pedido te espera en {oficina}", &datos);
        oficina.contexto = Contexto::Oficina;
        oficina.con_anticipo = None;
        let guardada = DatosPlantilla::nuevos(oficina).unwrap();
        assert_eq!(guardada.contexto, Contexto::Oficina);
        assert_eq!(
            guardada.para_aviso,
            Some(1),
            "los recordatorios de oficina son avisos"
        );
        assert_eq!(
            guardada.datos,
            ["guia", "oficina"],
            "en el orden de las variables"
        );

        let mut en_confirmacion = escrita("Recógelo en {oficina}", &[]);
        en_confirmacion.con_anticipo = None;
        let errores = DatosPlantilla::nuevos(en_confirmacion).unwrap_err();
        assert_eq!(
            errores[0].mensaje,
            "{oficina} no va en esta plantilla: es de las de oficina."
        );
        let solo_novedad = claves(&["novedad"]);
        let mut marcada = escrita("Hola", &solo_novedad);
        marcada.contexto = Contexto::Oficina;
        marcada.con_anticipo = None;
        let errores = DatosPlantilla::nuevos(marcada).unwrap_err();
        assert_eq!(errores[0].campo, "datos");

        let mut novedad = escrita("La transportadora dice: {novedad}", &[]);
        novedad.contexto = Contexto::Novedad;
        let campos: Vec<String> = DatosPlantilla::nuevos(novedad)
            .unwrap_err()
            .into_iter()
            .map(|e| e.campo)
            .collect();
        assert_eq!(
            campos,
            ["para_aviso", "con_anticipo"],
            "las de novedades no son de un aviso ni de anticipo"
        );
        assert_eq!(Contexto::desde_clave("oficina"), Some(Contexto::Oficina));
        assert_eq!(Contexto::desde_clave("general"), None);
    }
}
