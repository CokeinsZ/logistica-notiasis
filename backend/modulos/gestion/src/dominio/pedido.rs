//! Un pedido como lo necesita la gestión. Los datos son de `pedidos`, que los entrega por su API.

use jiff::Timestamp;
use jiff::civil::Date;
use nucleo::texto::normalizar;

/// Grupo «pendiente de confirmar» (el único que se gestiona en Mi día).
pub(crate) const PENDIENTE: &str = "pendiente_confirmacion";
/// Grupo «cancelado».
pub(crate) const CANCELADO: &str = "cancelado";
/// Grupo «novedad» (GES-18).
pub(crate) const NOVEDAD: &str = "novedad";
/// Grupo «en oficina» (GES-19).
pub(crate) const EN_OFICINA: &str = "en_oficina";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Linea {
    /// El producto del catálogo de la empresa, si se reconoció.
    pub(crate) producto: Option<i64>,
    pub(crate) nombre: String,
    pub(crate) cantidad: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Pedido {
    pub(crate) id: i64,
    /// Su cuenta (la fuente de `pedidos`): decide quién lo atiende (ver `asignacion`).
    pub(crate) fuente: i64,
    /// El número en Dropi: el que se copia para confirmarlo allá.
    pub(crate) id_externo: i64,
    pub(crate) creado_en: Timestamp,
    /// El día del pedido en la zona de su cuenta.
    pub(crate) fecha_creacion: Date,
    /// Tal como lo escribe Dropi.
    pub(crate) estado: String,
    pub(crate) estado_externo_id: i64,
    /// La clave de su grupo (`pendiente_confirmacion`, `cancelado`…).
    pub(crate) grupo: String,
    pub(crate) retirado: bool,
    pub(crate) cliente_id: Option<i64>,
    pub(crate) nombre_cliente: String,
    pub(crate) telefono: String,
    pub(crate) departamento: String,
    pub(crate) ciudad: String,
    /// El municipio reconocido por `envios`, si lo hay (para sugerir sus oficinas, ENV-08).
    pub(crate) municipio_id: Option<i32>,
    pub(crate) direccion: String,
    /// Como la escribe Dropi.
    pub(crate) transportadora: String,
    /// La del catálogo de `envios`, si se reconoció.
    pub(crate) transportadora_id: Option<i16>,
    pub(crate) guia: Option<String>,
    /// ISO 4217; los montos van en la unidad menor de esa moneda.
    pub(crate) moneda: String,
    pub(crate) total: i64,
    /// El nombre de la tienda en Dropi.
    pub(crate) tienda: Option<String>,
    pub(crate) notas_origen: Option<String>,
    /// GES-18 · La última novedad de la transportadora (dato personal). Dropi la deja después de solucionada:
    /// solo se muestra mientras está en novedad ([`Pedido::novedad_vigente`]).
    pub(crate) novedad: Option<String>,
    pub(crate) lineas: Vec<Linea>,
}

impl Pedido {
    pub(crate) fn pendiente(&self) -> bool {
        self.grupo == PENDIENTE && !self.retirado
    }

    /// GES-18 · La novedad de la transportadora, solo si el pedido está en novedad.
    pub(crate) fn novedad_vigente(&self) -> Option<&str> {
        self.novedad.as_deref().filter(|_| self.grupo == NOVEDAD)
    }

    /// «2 x CREMA FACIAL + 1 x SERUM».
    pub(crate) fn productos_con_cantidad(&self) -> String {
        self.lineas
            .iter()
            .map(|l| format!("{} x {}", l.cantidad, l.nombre.trim()))
            .collect::<Vec<_>>()
            .join(" + ")
    }

    /// Los nombres de sus productos, sin repetir, en orden.
    pub(crate) fn nombres_de_productos(&self) -> Vec<&str> {
        let mut nombres: Vec<&str> = Vec::new();
        for linea in &self.lineas {
            if !nombres.contains(&linea.nombre.as_str()) {
                nombres.push(&linea.nombre);
            }
        }
        nombres
    }

    pub(crate) fn unidades(&self) -> u32 {
        self.lineas.iter().map(|l| l.cantidad).sum()
    }

    /// GES-04 · Si coincide con lo que se busca en Mi día: número, nombre, ciudad, departamento, producto o
    /// dirección (sin tildes ni mayúsculas), o parte del celular desde 4 dígitos.
    pub(crate) fn coincide(&self, busqueda: &Busqueda) -> bool {
        if busqueda.texto.is_empty() {
            return true;
        }
        let productos: Vec<&str> = self.lineas.iter().map(|l| l.nombre.as_str()).collect();
        let texto = normalizar(&format!(
            "{} {} {} {} {} {}",
            self.id_externo,
            self.nombre_cliente,
            self.ciudad,
            self.departamento,
            productos.join(" "),
            self.direccion
        ));
        if texto.contains(&busqueda.texto) {
            return true;
        }
        busqueda.digitos.len() >= 4
            && self
                .telefono
                .chars()
                .filter(char::is_ascii_digit)
                .collect::<String>()
                .contains(&busqueda.digitos)
    }
}

/// Lo que se escribió en el buscador de Mi día, listo para comparar.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Busqueda {
    texto: String,
    digitos: String,
}

impl Busqueda {
    pub(crate) fn nueva(texto: &str) -> Self {
        Self {
            texto: normalizar(texto),
            digitos: texto.chars().filter(char::is_ascii_digit).collect(),
        }
    }

    /// No se escribió nada (o solo espacios o signos).
    pub(crate) fn vacia(&self) -> bool {
        self.texto.is_empty()
    }
}

#[cfg(test)]
pub(crate) mod pruebas {
    use jiff::civil::date;

    use super::*;

    /// Pedido pendiente de Laura Gómez en Medellín con 2 cremas, creado `dia`.
    pub(crate) fn pedido(id: i64, dia: Date) -> Pedido {
        Pedido {
            id,
            fuente: 1,
            id_externo: 70_000 + id,
            creado_en: nucleo::ZONA_HORARIA.to_timestamp(dia.at(10, 0, 0, 0)).unwrap(),
            fecha_creacion: dia,
            estado: "PENDIENTE CONFIRMACION".into(),
            estado_externo_id: 1,
            grupo: PENDIENTE.into(),
            retirado: false,
            cliente_id: Some(1),
            nombre_cliente: "Laura Gómez".into(),
            telefono: "300 111 2233".into(),
            departamento: "ANTIOQUIA".into(),
            ciudad: "MEDELLÍN".into(),
            municipio_id: None,
            direccion: "Calle 10 # 20-30".into(),
            transportadora: "COORDINADORA".into(),
            transportadora_id: None,
            guia: None,
            moneda: "COP".into(),
            total: 99_000,
            tienda: None,
            notas_origen: None,
            novedad: None,
            lineas: vec![Linea {
                producto: Some(5),
                nombre: "Crema facial".into(),
                cantidad: 2,
            }],
        }
    }

    #[test]
    fn busca_sin_tildes_por_numero_nombre_ciudad_producto_o_celular() {
        let p = pedido(1, date(2026, 12, 4));
        for texto in [
            "70001",
            "laura",
            "medellin",
            "CREMA",
            "antioquia",
            "calle 10",
            "1112",
            "",
        ] {
            assert!(p.coincide(&Busqueda::nueva(texto)), "{texto}");
        }
        // Tres dígitos del celular no bastan (salvo que estén en otro dato).
        assert!(!p.coincide(&Busqueda::nueva("223")));
        assert!(!p.coincide(&Busqueda::nueva("bogota")));
    }

    #[test]
    fn productos_con_cantidad_y_sin_repetir() {
        let mut p = pedido(1, date(2026, 12, 4));
        p.lineas.push(Linea {
            producto: None,
            nombre: "Serum".into(),
            cantidad: 1,
        });
        p.lineas.push(Linea {
            producto: Some(5),
            nombre: "Crema facial".into(),
            cantidad: 1,
        });
        assert_eq!(
            p.productos_con_cantidad(),
            "2 x Crema facial + 1 x Serum + 1 x Crema facial"
        );
        assert_eq!(p.nombres_de_productos(), ["Crema facial", "Serum"]);
        assert_eq!(p.unidades(), 4);
    }
}
