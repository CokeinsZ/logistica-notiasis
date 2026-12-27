//! CAJ-06 · El libro de Excel del reporte del periodo, con lo mismo que la pantalla: «Resumen» (los pedidos, el dinero, la
//! proyección y la caja, una fila por dato y moneda), «Pedidos por día» y, si se ven, «Cancelaciones» por motivo.

use plataforma::libro::{Celda, ErrorLibro, Hoja, xlsx};

use super::reporte::{CancelacionesDelReporte, DineroDelReporte, ReporteDelPeriodo};
use crate::dominio::PorGrupo;
use crate::dominio::proyeccion::Porcentaje;

pub(super) fn libro(r: &ReporteDelPeriodo) -> Result<Vec<u8>, ErrorLibro> {
    let mut hojas = vec![resumen(r), por_dia(r)];
    if let Some(c) = &r.cancelaciones {
        hojas.push(cancelaciones(c));
    }
    xlsx(&hojas)
}

/// Una fila del resumen: de qué parte es, el dato y lo que se sabe de él.
#[derive(Debug, Clone, Copy, Default)]
struct Dato {
    pedidos: Option<i64>,
    /// En la unidad menor.
    valor: Option<i64>,
    porcentaje: Option<f64>,
}

impl Dato {
    fn pedidos(n: impl Into<i64>) -> Self {
        Self {
            pedidos: Some(n.into()),
            ..Self::default()
        }
    }

    fn valor(v: impl Into<Option<i64>>) -> Self {
        Self {
            valor: v.into(),
            ..Self::default()
        }
    }

    fn y_valor(self, v: impl Into<Option<i64>>) -> Self {
        Self {
            valor: v.into(),
            ..self
        }
    }

    fn y_porcentaje(self, p: Option<f64>) -> Self {
        Self {
            porcentaje: p,
            ..self
        }
    }
}

/// Las filas del resumen, que van en una moneda (vacía: los conteos de todas).
struct Filas<'a> {
    filas: Vec<Vec<Celda>>,
    moneda: &'a str,
}

impl Filas<'_> {
    fn agregar(&mut self, parte: &str, nombre: &str, d: Dato) {
        self.filas.push(vec![
            Celda::texto(parte),
            Celda::texto(nombre),
            Celda::texto(self.moneda),
            d.pedidos.map_or(Celda::Vacia, Celda::Entero),
            d.valor.map_or(Celda::Vacia, |v| dinero(v, self.moneda)),
            d.porcentaje.map_or(Celda::Vacia, Celda::Decimal),
        ]);
    }
}

fn dinero(valor: i64, moneda: &str) -> Celda {
    Celda::Decimal(nucleo::moneda::en_unidad_mayor(valor, moneda))
}

/// Una parte de un total en %, con un decimal.
fn por_ciento(parte: u32, total: u32) -> Option<f64> {
    Porcentaje::de(parte, total).map(Porcentaje::valor)
}

/// Un valor sobre otro en %, con un decimal (puede pasar de 100).
#[allow(clippy::cast_precision_loss)]
fn del_valor(parte: i64, total: i64) -> Option<f64> {
    (total > 0).then(|| (parte as f64 * 1000.0 / total as f64).round() / 10.0)
}

fn resumen(r: &ReporteDelPeriodo) -> Hoja<'static> {
    let mut f = Filas {
        filas: Vec::new(),
        moneda: "",
    };
    let tienda = r.tienda.as_deref().unwrap_or("Todas las tiendas");
    f.agregar("Reporte", &format!("Tienda: {tienda}"), Dato::default());
    f.agregar(
        "Reporte",
        &format!("Del {} al {}", r.periodo.desde, r.periodo.hasta),
        Dato::default(),
    );
    match &r.dinero {
        None => pedidos(&mut f, &r.total, |_| None),
        Some(monedas) => {
            for d in monedas {
                f.moneda = &d.pedidos.moneda;
                de_la_moneda(&mut f, d);
            }
        }
    }
    Hoja {
        nombre: "Resumen",
        encabezados: vec!["Parte", "Dato", "Moneda", "Pedidos", "Valor", "%"],
        filas: f.filas,
    }
}

/// Cuántos hay en cada grupo, con su valor si se ve: los tres primeros, de los creados; los demás, de los confirmados.
fn pedidos(f: &mut Filas<'_>, g: &PorGrupo, valor: impl Fn(&str) -> Option<i64>) {
    let (creados, confirmados) = (g.total(), g.confirmados());
    for (nombre, clave, n, base) in [
        ("Creados", "creados", creados, creados),
        (
            "Pendientes",
            "pendiente_confirmacion",
            g.pendiente_confirmacion,
            creados,
        ),
        ("Cancelados", "cancelado", g.cancelado, creados),
        ("Confirmados", "confirmados", confirmados, creados),
        ("Por despachar", "por_despachar", g.por_despachar, confirmados),
        ("En camino", "en_camino", g.en_camino, confirmados),
        ("En oficina", "en_oficina", g.en_oficina, confirmados),
        ("En novedad", "novedad", g.novedad, confirmados),
        ("Entregados", "entregado", g.entregado, confirmados),
        ("Devueltos", "devolucion", g.devolucion, confirmados),
        (
            "Indemnizados o perdidos",
            "indemnizado_perdido",
            g.indemnizado_perdido,
            confirmados,
        ),
    ] {
        let dato = Dato::pedidos(n)
            .y_valor(valor(clave))
            .y_porcentaje(por_ciento(n, base));
        f.agregar("Pedidos", nombre, dato);
    }
}

fn de_la_moneda(f: &mut Filas<'_>, d: &DineroDelReporte) {
    let p = &d.pedidos;
    let (creados, confirmados) = (p.todos(), p.confirmados());
    // Los grupos vienen de la base ya revisados: sin uno desconocido.
    pedidos(f, &p.conteos().unwrap_or_default(), |clave| {
        Some(match clave {
            "creados" => creados.valor,
            "confirmados" => confirmados.valor,
            grupo => p.del_grupo(grupo).valor,
        })
    });

    let promedios = "Promedio por pedido confirmado";
    f.agregar(promedios, "Ticket", Dato::valor(confirmados.ticket_promedio()));
    f.agregar(promedios, "Flete", Dato::valor(confirmados.flete_promedio()));
    f.agregar(
        promedios,
        "Costo del producto",
        Dato::valor(confirmados.costo_promedio()),
    );
    f.agregar(
        promedios,
        "Ganancia",
        Dato::valor(confirmados.ganancia_promedio()),
    );

    let (pendientes, en_curso) = (p.del_grupo("pendiente_confirmacion"), p.en_curso());
    let sin_terminar = "Sin terminar";
    f.agregar(
        sin_terminar,
        "Ganancia de los pendientes si se entregan",
        Dato::pedidos(pendientes.pedidos).y_valor(pendientes.ganancia()),
    );
    f.agregar(
        sin_terminar,
        "En curso",
        Dato::pedidos(en_curso.pedidos).y_valor(en_curso.valor),
    );
    f.agregar(
        sin_terminar,
        "Fletes de lo que está en curso si se devuelve",
        Dato::valor(en_curso.fletes()),
    );
    f.agregar(
        sin_terminar,
        "Ganancia de lo que está en curso si se entrega",
        Dato::valor(en_curso.ganancia()),
    );

    proyeccion(f, d);
    caja(f, d);
}

fn proyeccion(f: &mut Filas<'_>, d: &DineroDelReporte) {
    let parte = "Proyección";
    let escrito = |p: Option<Porcentaje>| Dato::default().y_porcentaje(p.map(Porcentaje::valor));
    f.agregar(
        parte,
        "% de confirmación esperado",
        escrito(d.esperado.confirmacion),
    );
    f.agregar(parte, "% de devolución esperado", escrito(d.esperado.devolucion));
    let Some(p) = &d.proyeccion else { return };
    for (nombre, e) in [
        ("Confirmaciones", p.confirmaciones),
        ("Entregas", p.entregas),
        ("Devoluciones", p.devoluciones),
    ] {
        f.agregar(parte, nombre, Dato::pedidos(e.pedidos).y_valor(e.valor));
    }
    f.agregar(parte, "Ganancia de las entregas", Dato::valor(p.ganancia));
    f.agregar(parte, "Fletes de las devoluciones", Dato::valor(p.fletes));
    f.agregar(
        parte,
        "Utilidad de lo que no ha terminado",
        Dato::valor(p.utilidad()),
    );
}

fn caja(f: &mut Filas<'_>, d: &DineroDelReporte) {
    let parte = "Caja";
    let c = &d.caja;
    let creado = d.pedidos.todos().valor;
    f.agregar(
        parte,
        "Ingreso (ganancia de lo entregado)",
        Dato::valor(c.ingreso),
    );
    f.agregar(
        parte,
        "Devoluciones cobradas",
        Dato::valor(c.devoluciones_cobradas),
    );
    for (nombre, costo) in [
        ("Costos administrativos", c.costos.administrativos),
        ("Costos de publicidad", c.costos.publicidad),
    ] {
        f.agregar(
            parte,
            &format!("{nombre} (% del valor creado)"),
            Dato::valor(costo).y_porcentaje(del_valor(costo, creado)),
        );
    }
    let recibida = c.utilidad_recibida();
    f.agregar(
        parte,
        "Utilidad recibida (% sobre la inversión)",
        Dato::valor(recibida).y_porcentaje(c.sobre_la_inversion(recibida)),
    );
    let proyectada = c.utilidad_proyectada();
    f.agregar(
        parte,
        "Utilidad proyectada (% sobre la inversión)",
        Dato::valor(proyectada).y_porcentaje(proyectada.and_then(|u| c.sobre_la_inversion(u))),
    );
    for mes in &d.meses_sin_costos {
        f.agregar(parte, &format!("Faltan los costos de {mes}"), Dato::default());
    }
}

fn por_dia(r: &ReporteDelPeriodo) -> Hoja<'static> {
    let fila = |nombre: String, g: &PorGrupo| {
        let mut fila = vec![Celda::Texto(nombre)];
        fila.extend(
            [
                g.total(),
                g.pendiente_confirmacion,
                g.cancelado,
                g.confirmados(),
                g.por_despachar,
                g.en_camino,
                g.en_oficina,
                g.novedad,
                g.entregado,
                g.devolucion,
                g.indemnizado_perdido,
            ]
            .map(|n| Celda::Entero(n.into())),
        );
        fila
    };
    let mut filas: Vec<Vec<Celda>> = r.dias.iter().map(|(dia, g)| fila(dia.to_string(), g)).collect();
    filas.push(fila("Total".into(), &r.total));
    Hoja {
        nombre: "Pedidos por día",
        encabezados: vec![
            "Fecha",
            "Creados",
            "Pendientes",
            "Cancelados",
            "Confirmados",
            "Por despachar",
            "En camino",
            "En oficina",
            "En novedad",
            "Entregados",
            "Devueltos",
            "Indemnizados o perdidos",
        ],
        filas,
    }
}

/// Una fila por motivo y moneda (sin `ver_valores`, o si solo hay cancelados sin valor, una por motivo).
fn cancelaciones(c: &CancelacionesDelReporte) -> Hoja<'static> {
    let mut filas = Vec::new();
    for m in &c.motivos {
        let nombre = m.motivo.as_deref().unwrap_or("Sin motivo");
        let porcentaje = por_ciento(m.pedidos, c.cancelados).map_or(Celda::Vacia, Celda::Decimal);
        let comunes = [Celda::texto(nombre), Celda::Entero(m.pedidos.into()), porcentaje];
        let mut valores = c
            .valores
            .iter()
            .flatten()
            .filter(|v| v.motivo == m.motivo)
            .peekable();
        if valores.peek().is_none() {
            filas.push([&comunes[..], &[Celda::Vacia, Celda::Vacia]].concat());
        }
        for (i, v) in valores.enumerate() {
            let valor = [Celda::texto(&v.moneda), dinero(v.valor, &v.moneda)];
            // El conteo es del motivo en todas las monedas: va una vez, para que la columna se pueda sumar.
            let iniciales = if i == 0 {
                comunes.clone()
            } else {
                [Celda::texto(nombre), Celda::Vacia, Celda::Vacia]
            };
            filas.push([&iniciales[..], &valor[..]].concat());
        }
    }
    Hoja {
        nombre: "Cancelaciones",
        encabezados: vec!["Motivo", "Pedidos", "%", "Moneda", "Valor"],
        filas,
    }
}
