//! El informe de la importación: cuántas filas se leyeron, se importaron, ya estaban o se omitieron (y por qué). Sin
//! datos de clientes: solo cuentas, fechas y nombres del equipo.

use std::collections::BTreeMap;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Pestana {
    Usuarios,
    Estados,
    Gestiones,
    Bitacora,
    Cambios,
    Cortes,
    Productos,
    Transportadoras,
    Oficinas,
}

impl Pestana {
    pub(crate) fn nombre(self) -> &'static str {
        match self {
            Self::Usuarios => "Usuarios",
            Self::Estados => "Estados",
            Self::Gestiones => "Gestiones",
            Self::Bitacora => "Bitácora",
            Self::Cambios => "Cambios",
            Self::Cortes => "Cortes",
            Self::Productos => "Productos",
            Self::Transportadoras => "Transportadoras",
            Self::Oficinas => "Oficinas",
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct Conteo {
    pub leidas: usize,
    pub importadas: usize,
    pub ya_estaban: usize,
    pub omitidas: BTreeMap<&'static str, usize>,
    /// Detalles de lo importado (p. ej. «3 nuevos, 2 con el grupo del Sheets»).
    pub notas: Vec<String>,
}

#[derive(Debug, Default, Clone)]
pub struct Informe {
    pub empresa: String,
    pub simulacro: bool,
    pub pestanas: BTreeMap<Pestana, Conteo>,
    pub configuracion: Vec<String>,
    /// Personas del historial que no estaban en Usuarios: quedan como miembros bloqueados.
    pub personas_sin_cuenta: Vec<String>,
    /// Pedidos del historial que no están en la plataforma (fuera del historial que trajo Dropi): cuántos y de qué días.
    pub pedidos_ausentes: Option<(usize, String, String)>,
    pub comparacion_pedidos: Vec<String>,
    /// Cuentas nuevas que necesitan su enlace de activación (usuarios, no datos de clientes).
    pub cuentas_nuevas: Vec<String>,
}

impl Informe {
    pub(crate) fn conteo(&mut self, pestana: Pestana) -> &mut Conteo {
        self.pestanas.entry(pestana).or_default()
    }
    pub(crate) fn leida(&mut self, pestana: Pestana) {
        self.conteo(pestana).leidas += 1;
    }
    pub(crate) fn omitida(&mut self, pestana: Pestana, motivo: &'static str) {
        self.omitidas(pestana, motivo, 1);
    }
    pub(crate) fn omitidas(&mut self, pestana: Pestana, motivo: &'static str, cuantas: usize) {
        if cuantas > 0 {
            *self.conteo(pestana).omitidas.entry(motivo).or_insert(0) += cuantas;
        }
    }
    pub(crate) fn nota(&mut self, pestana: Pestana, nota: String) {
        self.conteo(pestana).notas.push(nota);
    }
}

impl fmt::Display for Informe {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "Importación del Google Sheets a «{}»", self.empresa)?;
        if self.simulacro {
            writeln!(f, "SIMULACRO: no se guardó nada. Así quedaría:")?;
        }
        for (pestana, c) in &self.pestanas {
            write!(
                f,
                "\n{}: {} filas · {} importadas",
                pestana.nombre(),
                c.leidas,
                c.importadas
            )?;
            if c.ya_estaban > 0 {
                write!(f, " · {} ya estaban", c.ya_estaban)?;
            }
            writeln!(f)?;
            for nota in &c.notas {
                writeln!(f, "  - {nota}")?;
            }
            for (motivo, cuantas) in &c.omitidas {
                writeln!(f, "  - omitidas: {cuantas} {motivo}")?;
            }
        }
        if !self.configuracion.is_empty() {
            writeln!(f, "\nConfiguración (CONFIG):")?;
            for linea in &self.configuracion {
                writeln!(f, "  - {linea}")?;
            }
        }
        if !self.personas_sin_cuenta.is_empty() {
            writeln!(
                f,
                "\nPersonas del historial que no están en Usuarios (quedan como miembros retirados, sin acceso): {}",
                self.personas_sin_cuenta.join(", ")
            )?;
        }
        if let Some((cuantos, desde, hasta)) = &self.pedidos_ausentes {
            writeln!(
                f,
                "\nPedidos del historial que no están en la plataforma: {cuantos} (del {desde} al {hasta}). Sus \
                 gestiones, notas y cambios no se importan: traiga ese historial de Dropi y vuelva a importar."
            )?;
        }
        if !self.cuentas_nuevas.is_empty() {
            writeln!(
                f,
                "\nCuentas nuevas, sin contraseña ({}): {}. Para entrar necesitan su enlace de activación: el \
                 administrador lo genera en Equipo (o `notiasis enlace-acceso <usuario>`).",
                self.cuentas_nuevas.len(),
                self.cuentas_nuevas.join(", ")
            )?;
        }
        if !self.comparacion_pedidos.is_empty() {
            writeln!(
                f,
                "\nPedidos Dropi (la hoja contra la plataforma, por día de creación):"
            )?;
            for linea in &self.comparacion_pedidos {
                writeln!(f, "  - {linea}")?;
            }
        }
        Ok(())
    }
}
