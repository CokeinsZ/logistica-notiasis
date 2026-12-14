//! Mi día (GES-01, GES-04 y GES-12): dónde va cada pedido pendiente, los filtros, la ruta del día y el orden
//! de las tarjetas. Lo que ya tiene marca (confirmado o cancelado) sale de la ruta y espera en la bandeja «Por
//! pasar a Dropi» (GES-20); un programado para otro día se esconde hasta ese día.
//!
//! Mi día muestra hasta el «Día 7» (pedido del dueño, 13/12/2026): lo que lleva más espera en un apartado de la
//! página de Pedidos (filtro `viejos`) y sale en Mi día solo si se busca.

use std::cmp::Reverse;
use std::collections::HashMap;

use jiff::civil::Date;
use nucleo::texto::normalizar;

use super::{Busqueda, Color, EstadoDeGestion, Pedido};

/// Hasta cuántas tarjetas devuelve Mi día (como el sistema anterior: con más, conviene filtrar).
pub(crate) const MAXIMO_DE_TARJETAS: usize = 300;

/// Mi día muestra hasta el «Día 7» (creado hace 6 días o menos); lo que lleva más espera en el apartado de Pedidos.
pub(crate) const HASTA_EL_DIA: i32 = 7;

/// Un pedido pendiente con su estado de gestión y su color.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Pendiente {
    pub(crate) pedido: Pedido,
    pub(crate) estado: EstadoDeGestion,
    pub(crate) color: Color,
    pub(crate) dias: i32,
    /// GES-15 · En el Mi día de una persona, otra lo está gestionando: va al final de su color.
    pub(crate) tomado_por_otra: bool,
}

/// Dónde va un pendiente.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lugar {
    /// En la ruta del día, para trabajarlo.
    Ruta,
    /// Programado para otro día: escondido hasta entonces (solo sale con el filtro «Programados»).
    Programado,
    /// Ya tiene marca: espera en «Por pasar a Dropi».
    PorPasar,
    /// Pasó del «Día 7» sin marca: fuera de Mi día (salvo que se busque), en el apartado de Pedidos.
    Viejo,
}

impl Pendiente {
    pub(crate) fn nuevo(pedido: Pedido, estado: EstadoDeGestion, hoy: Date) -> Self {
        Self {
            color: Color::de(pedido.fecha_creacion, hoy),
            dias: Color::dias(pedido.fecha_creacion, hoy),
            pedido,
            estado,
            tomado_por_otra: false,
        }
    }

    pub(crate) fn lugar(&self, hoy: Date) -> Lugar {
        if self.estado.marca.is_none() && self.viejo() {
            Lugar::Viejo
        } else {
            self.lugar_sin_edad(hoy)
        }
    }

    /// Pasó del «Día 7».
    pub(crate) fn viejo(&self) -> bool {
        self.dias >= HASTA_EL_DIA
    }

    /// Dónde iría sin mirar cuánto lleva: así sale un viejo que se busca en Mi día.
    fn lugar_sin_edad(&self, hoy: Date) -> Lugar {
        if self.estado.marca.is_some() {
            Lugar::PorPasar
        } else if self.estado.programada_para.is_some_and(|dia| dia > hoy) {
            Lugar::Programado
        } else {
            Lugar::Ruta
        }
    }

    /// Programado para hoy (o para un día que ya pasó y nadie lo volvió a trabajar).
    pub(crate) fn programado_para_hoy(&self, hoy: Date) -> bool {
        self.estado.programada_para.is_some_and(|dia| dia <= hoy)
    }

    /// Primero lo que no tiene ninguna gestión, luego lo trabajado otro día, después lo trabajado hoy y al final lo
    /// que otra persona está gestionando.
    fn turno(&self) -> u8 {
        if self.tomado_por_otra {
            3
        } else if self.estado.gestiones == 0 {
            0
        } else if self.estado.hecha_hoy {
            2
        } else {
            1
        }
    }

    fn tiene_producto(&self, producto: &str) -> bool {
        self.pedido
            .lineas
            .iter()
            .any(|l| normalizar(&l.nombre) == producto)
    }
}

/// Filtros de Mi día (GES-04).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Filtro {
    #[default]
    Todos,
    SinGestion,
    /// Su último aviso fue el 1.
    Aviso1,
    Aviso2,
    EsperandoAnticipo,
    /// Todos los programados, también los de otro día.
    Programados,
    /// Los que pasaron del «Día 7» (el apartado de Pedidos), programados o no.
    Viejos,
}

impl Filtro {
    /// `buscando`: lo que se busca sale aunque haya pasado del «Día 7», en el filtro donde estaría si no.
    fn cumple(self, p: &Pendiente, hoy: Date, buscando: bool) -> bool {
        let lugar = match p.lugar(hoy) {
            Lugar::Viejo if buscando && self != Self::Viejos => p.lugar_sin_edad(hoy),
            lugar => lugar,
        };
        match self {
            Self::Viejos => lugar == Lugar::Viejo,
            Self::Programados => {
                matches!(lugar, Lugar::Ruta | Lugar::Programado) && p.estado.programada_para.is_some()
            }
            _ if lugar != Lugar::Ruta => false,
            Self::Todos => true,
            Self::SinGestion => p.estado.gestiones == 0,
            Self::Aviso1 => p.estado.aviso == 1,
            Self::Aviso2 => p.estado.aviso == 2,
            Self::EsperandoAnticipo => p.estado.esperando_anticipo,
        }
    }
}

/// Lo que se pide ver en Mi día.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Criterios {
    pub(crate) filtro: Filtro,
    pub(crate) color: Option<Color>,
    /// Nombre del producto, ya normalizado.
    pub(crate) producto: Option<String>,
    pub(crate) busqueda: Busqueda,
}

/// Cuántos hay en cada filtro (sobre todos los pendientes, sin el color, el producto ni la búsqueda).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Conteos {
    pub(crate) todos: usize,
    pub(crate) sin_gestion: usize,
    pub(crate) aviso_1: usize,
    pub(crate) aviso_2: usize,
    pub(crate) esperando_anticipo: usize,
    pub(crate) programados: usize,
    /// Programados para hoy (están en la ruta).
    pub(crate) programados_hoy: usize,
    pub(crate) por_pasar_a_dropi: usize,
    /// Los que pasaron del «Día 7» sin marca.
    pub(crate) viejos: usize,
}

pub(crate) fn conteos(pendientes: &[Pendiente], hoy: Date) -> Conteos {
    let cuantos = |filtro: Filtro| pendientes.iter().filter(|p| filtro.cumple(p, hoy, false)).count();
    Conteos {
        todos: cuantos(Filtro::Todos),
        sin_gestion: cuantos(Filtro::SinGestion),
        aviso_1: cuantos(Filtro::Aviso1),
        aviso_2: cuantos(Filtro::Aviso2),
        esperando_anticipo: cuantos(Filtro::EsperandoAnticipo),
        programados: cuantos(Filtro::Programados),
        programados_hoy: pendientes
            .iter()
            .filter(|p| p.lugar(hoy) == Lugar::Ruta && p.programado_para_hoy(hoy))
            .count(),
        por_pasar_a_dropi: pendientes
            .iter()
            .filter(|p| p.lugar(hoy) == Lugar::PorPasar)
            .count(),
        viejos: cuantos(Filtro::Viejos),
    }
}

/// Un paso de la ruta del día: los pedidos de un color que hay que trabajar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Paso {
    pub(crate) color: Color,
    pub(crate) total: usize,
    pub(crate) sin_gestion: usize,
    pub(crate) hechos_hoy: usize,
}

/// GES-01 · La ruta del día: Día 3 a 7, Día 2 y Día 1, con lo que falta en cada paso.
pub(crate) fn ruta(pendientes: &[Pendiente], hoy: Date) -> [Paso; 3] {
    Color::RUTA.map(|color| {
        let del_color: Vec<&Pendiente> = pendientes
            .iter()
            .filter(|p| p.color == color && p.lugar(hoy) == Lugar::Ruta)
            .collect();
        Paso {
            color,
            total: del_color.len(),
            sin_gestion: del_color.iter().filter(|p| p.estado.gestiones == 0).count(),
            hechos_hoy: del_color.iter().filter(|p| p.estado.hecha_hoy).count(),
        }
    })
}

/// Un producto de los pedidos de la ruta, para el selector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProductoEnRuta {
    pub(crate) nombre: String,
    pub(crate) pedidos: usize,
}

/// Los productos de los pedidos de la ruta, del que más pedidos tiene al que menos.
pub(crate) fn productos(pendientes: &[Pendiente], hoy: Date) -> Vec<ProductoEnRuta> {
    let mut por_nombre: HashMap<String, ProductoEnRuta> = HashMap::new();
    for p in pendientes.iter().filter(|p| p.lugar(hoy) == Lugar::Ruta) {
        let mut vistos: Vec<String> = Vec::new();
        for linea in &p.pedido.lineas {
            let clave = normalizar(&linea.nombre);
            if clave.is_empty() || vistos.contains(&clave) {
                continue;
            }
            por_nombre
                .entry(clave.clone())
                .or_insert_with(|| ProductoEnRuta {
                    nombre: linea.nombre.trim().to_owned(),
                    pedidos: 0,
                })
                .pedidos += 1;
            vistos.push(clave);
        }
    }
    let mut lista: Vec<ProductoEnRuta> = por_nombre.into_values().collect();
    lista.sort_by(|a, b| {
        (Reverse(a.pedidos), normalizar(&a.nombre)).cmp(&(Reverse(b.pedidos), normalizar(&b.nombre)))
    });
    lista
}

/// GES-01 y GES-04 · Los pendientes que cumplen los criterios, en el orden de trabajo: por color (primero
/// los más viejos), dentro de cada color primero lo que no tiene gestión y al final lo trabajado hoy, y del
/// más viejo al más nuevo. Los programados se ordenan por su día. Lo que pasó del «Día 7» sale solo con el filtro
/// `Viejos` o si se busca. Devuelve hasta `limite` y cuántos cumplen.
pub(crate) fn seleccionar<'a>(
    pendientes: &'a [Pendiente],
    criterios: &Criterios,
    hoy: Date,
    limite: usize,
) -> (Vec<&'a Pendiente>, usize) {
    let buscando = !criterios.busqueda.vacia();
    let mut elegidos: Vec<&Pendiente> = pendientes
        .iter()
        .filter(|p| criterios.filtro.cumple(p, hoy, buscando))
        .filter(|p| criterios.color.is_none_or(|c| p.color == c))
        .filter(|p| criterios.producto.as_deref().is_none_or(|x| p.tiene_producto(x)))
        .filter(|p| p.pedido.coincide(&criterios.busqueda))
        .collect();
    if criterios.filtro == Filtro::Programados {
        elegidos.sort_by_key(|p| (p.estado.programada_para, p.pedido.creado_en, p.pedido.id));
    } else {
        elegidos.sort_by_key(|p| (p.color, p.turno(), p.pedido.creado_en, p.pedido.id));
    }
    let total = elegidos.len();
    elegidos.truncate(limite);
    (elegidos, total)
}

#[cfg(test)]
mod pruebas {
    use jiff::civil::date;

    use super::*;
    use crate::dominio::Resultado;
    use crate::dominio::gestion::pruebas::gestion;
    use crate::dominio::pedido::pruebas::pedido;

    const HOY: Date = date(2026, 12, 4);

    fn pendiente(id: i64, dia: Date, gestiones: &[crate::dominio::Gestion]) -> Pendiente {
        let mut p = pedido(id, dia);
        p.id_externo = 70_000 + id;
        let gestiones: Vec<_> = gestiones
            .iter()
            .cloned()
            .map(|mut g| {
                g.pedido = id;
                g
            })
            .collect();
        Pendiente::nuevo(p, EstadoDeGestion::de(&gestiones, HOY), HOY)
    }

    fn ids(elegidos: &[&Pendiente]) -> Vec<i64> {
        elegidos.iter().map(|p| p.pedido.id).collect()
    }

    #[test]
    fn la_ruta_va_por_color_y_dentro_de_cada_uno_primero_lo_que_no_tiene_gestion() {
        let ayer = date(2026, 12, 3);
        let viejo = date(2026, 11, 28);
        let pendientes = vec![
            pendiente(1, HOY, &[]),
            pendiente(2, viejo, &[gestion(1, Resultado::Aviso1, HOY, 8)]),
            pendiente(3, viejo, &[gestion(2, Resultado::Aviso1, ayer, 8)]),
            pendiente(4, viejo, &[]),
            pendiente(5, ayer, &[]),
        ];
        let (elegidos, total) = seleccionar(&pendientes, &Criterios::default(), HOY, 300);
        assert_eq!(total, 5);
        // Rojo: sin gestión (4), trabajado otro día (3), trabajado hoy (2); luego amarillo y verde.
        assert_eq!(ids(&elegidos), [4, 3, 2, 5, 1]);

        let pasos = ruta(&pendientes, HOY);
        assert_eq!(pasos[0].color, Color::Rojo);
        assert_eq!(
            (pasos[0].total, pasos[0].sin_gestion, pasos[0].hechos_hoy),
            (3, 1, 1)
        );
        assert_eq!((pasos[1].total, pasos[2].total), (1, 1));
    }

    #[test]
    fn lo_que_otra_persona_esta_gestionando_va_al_final_de_su_color() {
        let mut tomado = pendiente(1, HOY, &[]);
        tomado.tomado_por_otra = true;
        let pendientes = vec![
            tomado,
            pendiente(2, HOY, &[gestion(1, Resultado::Aviso1, HOY, 8)]),
            pendiente(3, date(2026, 12, 3), &[]),
        ];
        let (elegidos, _) = seleccionar(&pendientes, &Criterios::default(), HOY, 300);
        assert_eq!(
            ids(&elegidos),
            [3, 2, 1],
            "el amarillo primero; en el verde, el tomado al final"
        );
    }

    #[test]
    fn lo_marcado_y_lo_programado_para_otro_dia_salen_de_la_ruta() {
        let mut programado = gestion(1, Resultado::Programado, HOY, 9);
        programado.programada_para = Some(date(2026, 12, 6));
        let mut programado_hoy = gestion(2, Resultado::Programado, date(2026, 12, 1), 9);
        programado_hoy.programada_para = Some(HOY);
        let pendientes = vec![
            pendiente(1, HOY, &[programado]),
            pendiente(2, HOY, &[gestion(3, Resultado::Confirmado, HOY, 9)]),
            pendiente(3, HOY, &[programado_hoy]),
            pendiente(4, HOY, &[]),
        ];
        assert_eq!(pendientes[0].lugar(HOY), Lugar::Programado);
        assert_eq!(pendientes[1].lugar(HOY), Lugar::PorPasar);
        assert_eq!(pendientes[2].lugar(HOY), Lugar::Ruta);
        assert!(pendientes[2].programado_para_hoy(HOY));

        let (todos, _) = seleccionar(&pendientes, &Criterios::default(), HOY, 300);
        assert_eq!(ids(&todos), [4, 3], "el que no tiene gestión primero");
        let programados = Criterios {
            filtro: Filtro::Programados,
            ..Criterios::default()
        };
        let (elegidos, _) = seleccionar(&pendientes, &programados, HOY, 300);
        assert_eq!(ids(&elegidos), [3, 1], "por su día: hoy y luego el 6");

        let c = conteos(&pendientes, HOY);
        assert_eq!(
            (c.todos, c.programados, c.programados_hoy, c.por_pasar_a_dropi),
            (2, 2, 1, 1)
        );
    }

    #[test]
    fn hasta_el_dia_7_en_mi_dia_y_lo_mas_viejo_en_su_apartado_o_si_se_busca() {
        let dia_7 = date(2026, 11, 28);
        let dia_8 = date(2026, 11, 27);
        let mut programado = gestion(1, Resultado::Programado, HOY, 9);
        programado.programada_para = Some(date(2026, 12, 9));
        let mut viejo_programado = pendiente(4, dia_8, &[programado]);
        viejo_programado.pedido.nombre_cliente = "Mario Ruiz".into();
        let pendientes = vec![
            pendiente(1, dia_7, &[]),
            pendiente(2, dia_8, &[]),
            pendiente(3, date(2026, 10, 1), &[gestion(2, Resultado::Confirmado, HOY, 9)]),
            viejo_programado,
            pendiente(5, HOY, &[]),
        ];
        assert_eq!(pendientes[0].lugar(HOY), Lugar::Ruta, "el Día 7 sigue en la ruta");
        assert_eq!(pendientes[1].lugar(HOY), Lugar::Viejo, "el Día 8 ya no");
        assert_eq!(
            pendientes[2].lugar(HOY),
            Lugar::PorPasar,
            "lo marcado espera en «Por pasar a Dropi» aunque sea viejo"
        );
        assert_eq!(pendientes[3].lugar(HOY), Lugar::Viejo);

        let (todos, total) = seleccionar(&pendientes, &Criterios::default(), HOY, 300);
        assert_eq!((ids(&todos), total), (vec![1, 5], 2));
        assert_eq!(ruta(&pendientes, HOY)[0].total, 1, "el rojo es del Día 3 al 7");
        let c = conteos(&pendientes, HOY);
        assert_eq!(
            (c.todos, c.programados, c.por_pasar_a_dropi, c.viejos),
            (2, 0, 1, 2)
        );

        let viejos = Criterios {
            filtro: Filtro::Viejos,
            ..Criterios::default()
        };
        assert_eq!(
            ids(&seleccionar(&pendientes, &viejos, HOY, 300).0),
            [2, 4],
            "primero el que no tiene gestión"
        );

        // Buscado, sale en Mi día donde estaría: el programado para otro día, solo en «Programados».
        let buscar = |texto: &str, filtro: Filtro| Criterios {
            filtro,
            busqueda: Busqueda::nueva(texto),
            ..Criterios::default()
        };
        let numero = pendientes[1].pedido.id_externo.to_string();
        assert_eq!(
            ids(&seleccionar(&pendientes, &buscar(&numero, Filtro::Todos), HOY, 300).0),
            [2]
        );
        assert!(
            seleccionar(&pendientes, &buscar("mario", Filtro::Todos), HOY, 300)
                .0
                .is_empty()
        );
        assert_eq!(
            ids(&seleccionar(&pendientes, &buscar("mario", Filtro::Programados), HOY, 300).0),
            [4]
        );
        assert_eq!(
            ids(&seleccionar(&pendientes, &buscar("mario", Filtro::Viejos), HOY, 300).0),
            [4]
        );
    }

    #[test]
    fn filtros_de_aviso_anticipo_y_sin_gestion() {
        let mut con_anticipo = gestion(3, Resultado::Aviso2, HOY, 9);
        con_anticipo.esperando_anticipo = true;
        let pendientes = vec![
            pendiente(1, HOY, &[]),
            pendiente(2, HOY, &[gestion(1, Resultado::Aviso1, HOY, 8)]),
            pendiente(3, HOY, &[gestion(2, Resultado::Aviso1, HOY, 8), con_anticipo]),
        ];
        let c = conteos(&pendientes, HOY);
        assert_eq!(
            (c.todos, c.sin_gestion, c.aviso_1, c.aviso_2, c.esperando_anticipo),
            (3, 1, 1, 1, 1)
        );
        for (filtro, esperado) in [
            (Filtro::SinGestion, vec![1]),
            (Filtro::Aviso1, vec![2]),
            (Filtro::Aviso2, vec![3]),
            (Filtro::EsperandoAnticipo, vec![3]),
        ] {
            let criterios = Criterios {
                filtro,
                ..Criterios::default()
            };
            assert_eq!(
                ids(&seleccionar(&pendientes, &criterios, HOY, 300).0),
                esperado,
                "{filtro:?}"
            );
        }
    }

    #[test]
    fn color_producto_busqueda_y_tope() {
        let mut otro = pendiente(2, date(2026, 12, 3), &[]);
        otro.pedido.lineas[0].nombre = "Sérum Vitamina C".into();
        otro.pedido.nombre_cliente = "Mario Ruiz".into();
        let pendientes = vec![pendiente(1, HOY, &[]), otro, pendiente(3, HOY, &[])];

        let amarillos = Criterios {
            color: Some(Color::Amarillo),
            ..Criterios::default()
        };
        assert_eq!(ids(&seleccionar(&pendientes, &amarillos, HOY, 300).0), [2]);
        let serum = Criterios {
            producto: Some(normalizar("SERUM vitamina c")),
            ..Criterios::default()
        };
        assert_eq!(ids(&seleccionar(&pendientes, &serum, HOY, 300).0), [2]);
        let mario = Criterios {
            busqueda: Busqueda::nueva("mario"),
            ..Criterios::default()
        };
        assert_eq!(ids(&seleccionar(&pendientes, &mario, HOY, 300).0), [2]);

        let (elegidos, total) = seleccionar(&pendientes, &Criterios::default(), HOY, 2);
        assert_eq!(
            (elegidos.len(), total),
            (2, 3),
            "hasta el tope, pero dice cuántos cumplen"
        );

        let lista = productos(&pendientes, HOY);
        assert_eq!(lista[0].nombre, "Crema facial");
        assert_eq!(lista[0].pedidos, 2);
        assert_eq!(lista[1].nombre, "Sérum Vitamina C");
    }
}
