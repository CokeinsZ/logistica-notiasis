//! Cuántas peticiones se le pueden hacer a Dropi (ADR 0006). Dropi da 50 por minuto a cada cuenta y la tienda
//! puede tener otras integraciones que las comparten: la plataforma nunca usa más de 30 en cualquier ventana
//! de 60 s, y si Dropi dice que quedan 20 o menos no pide nada más hasta que pase el minuto. `Retry-After` y
//! los 429 se respetan siempre. Además hay un tope global, para todas las cuentas juntas.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Peticiones propias por cuenta en cualquier ventana.
pub(crate) const POR_CUENTA: usize = 30;
/// Si Dropi informa que quedan estas o menos, la cuenta espera a que pase la ventana.
pub(crate) const MINIMO_RESTANTE: u32 = 20;
pub(crate) const VENTANA: Duration = Duration::from_secs(60);

/// Una ventana deslizante: a lo sumo `limite` marcas en cualquier lapso de `duracion`.
#[derive(Debug, Clone)]
pub(crate) struct Ventana {
    limite: usize,
    duracion: Duration,
    marcas: VecDeque<Instant>,
}

impl Ventana {
    pub(crate) fn nueva(limite: usize, duracion: Duration) -> Self {
        Self {
            limite: limite.max(1),
            duracion,
            marcas: VecDeque::new(),
        }
    }

    /// Cuánto falta para poder hacer otra (cero: ya se puede).
    pub(crate) fn espera(&mut self, ahora: Instant) -> Duration {
        while self
            .marcas
            .front()
            .is_some_and(|m| ahora.saturating_duration_since(*m) >= self.duracion)
        {
            self.marcas.pop_front();
        }
        if self.marcas.len() < self.limite {
            return Duration::ZERO;
        }
        self.marcas.front().map_or(Duration::ZERO, |m| {
            (*m + self.duracion).saturating_duration_since(ahora)
        })
    }

    pub(crate) fn registrar(&mut self, ahora: Instant) {
        self.marcas.push_back(ahora);
    }

    /// Cuántas se pueden hacer ya, sin esperar.
    pub(crate) fn disponibles(&mut self, ahora: Instant) -> usize {
        // `espera` saca las que ya salieron de la ventana.
        let _ = self.espera(ahora);
        self.limite.saturating_sub(self.marcas.len())
    }
}

/// Lo que Dropi dijo de su límite en una respuesta.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Senales {
    /// `x-ratelimit-remaining`.
    pub(crate) restantes: Option<u32>,
    /// `Retry-After`.
    pub(crate) reintentar_en: Option<Duration>,
    /// Respondió 429.
    pub(crate) limitada: bool,
}

/// Las reglas de una cuenta.
#[derive(Debug, Clone)]
pub(crate) struct LimiteDeCuenta {
    ventana: Ventana,
    duracion: Duration,
    minimo_restante: u32,
    bloqueada_hasta: Option<Instant>,
}

impl LimiteDeCuenta {
    pub(crate) fn nuevo(por_cuenta: usize, duracion: Duration, minimo_restante: u32) -> Self {
        Self {
            ventana: Ventana::nueva(por_cuenta, duracion),
            duracion,
            minimo_restante,
            bloqueada_hasta: None,
        }
    }

    /// Cuánto falta para poder pedir (cero: ya se puede).
    pub(crate) fn espera(&mut self, ahora: Instant) -> Duration {
        let bloqueo = self
            .bloqueada_hasta
            .map_or(Duration::ZERO, |h| h.saturating_duration_since(ahora));
        bloqueo.max(self.ventana.espera(ahora))
    }

    pub(crate) fn registrar_peticion(&mut self, ahora: Instant) {
        self.ventana.registrar(ahora);
    }

    /// Cuántas se pueden hacer ya, sin esperar (ninguna mientras esté bloqueada).
    pub(crate) fn disponibles(&mut self, ahora: Instant) -> usize {
        if self.bloqueada_hasta.is_some_and(|h| h > ahora) {
            0
        } else {
            self.ventana.disponibles(ahora)
        }
    }

    /// Lo que dijo Dropi: con pocas restantes o un 429, la cuenta espera (lo que pida `Retry-After` o, si no
    /// lo dice, una ventana entera).
    pub(crate) fn registrar_respuesta(&mut self, ahora: Instant, senales: Senales) {
        let pocas = senales.restantes.is_some_and(|r| r <= self.minimo_restante);
        if senales.limitada || pocas || senales.reintentar_en.is_some() {
            let espera = senales.reintentar_en.unwrap_or(self.duracion);
            self.bloquear_hasta(ahora + espera);
        }
    }

    /// No pedir nada antes de `hasta` (p. ej. al arrancar, si la cuenta pidió hace menos de un minuto).
    pub(crate) fn bloquear_hasta(&mut self, hasta: Instant) {
        self.bloqueada_hasta = Some(self.bloqueada_hasta.map_or(hasta, |h| h.max(hasta)));
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const S: Duration = Duration::from_secs(1);

    #[test]
    fn la_ventana_deja_pasar_el_limite_y_luego_espera_a_la_mas_vieja() {
        let t0 = Instant::now();
        let mut v = Ventana::nueva(3, 60 * S);
        for i in 0..3 {
            assert_eq!(v.espera(t0 + i * S), Duration::ZERO);
            v.registrar(t0 + i * S);
        }
        assert_eq!(v.espera(t0 + 10 * S), 50 * S);
        assert_eq!(
            v.espera(t0 + 60 * S),
            Duration::ZERO,
            "la primera ya salió de la ventana"
        );
        v.registrar(t0 + 60 * S);
        assert_eq!(v.espera(t0 + 60 * S), S, "ahora la más vieja es la del segundo 1");
    }

    #[test]
    fn las_disponibles_son_las_que_quedan_en_la_ventana_y_ninguna_si_esta_bloqueada() {
        let t0 = Instant::now();
        let mut c = LimiteDeCuenta::nuevo(POR_CUENTA, VENTANA, MINIMO_RESTANTE);
        assert_eq!(c.disponibles(t0), 30);
        for i in 0..12 {
            c.registrar_peticion(t0 + i * S);
        }
        assert_eq!(c.disponibles(t0 + 12 * S), 18);
        assert_eq!(
            c.disponibles(t0 + 61 * S),
            20,
            "salieron las de los segundos 0 y 1"
        );
        c.registrar_respuesta(
            t0 + 62 * S,
            Senales {
                restantes: Some(15),
                ..Senales::default()
            },
        );
        assert_eq!(c.disponibles(t0 + 63 * S), 0, "Dropi dijo que quedan pocas");
        assert_eq!(c.disponibles(t0 + 123 * S), 30);
    }

    #[test]
    fn una_cuenta_nunca_pasa_de_30_por_minuto() {
        let t0 = Instant::now();
        let mut c = LimiteDeCuenta::nuevo(POR_CUENTA, VENTANA, MINIMO_RESTANTE);
        let mut hechas = 0;
        let mut t = t0;
        while t < t0 + 60 * S {
            if c.espera(t).is_zero() {
                c.registrar_peticion(t);
                c.registrar_respuesta(
                    t,
                    Senales {
                        restantes: Some(49),
                        ..Senales::default()
                    },
                );
                hechas += 1;
            }
            t += Duration::from_millis(100);
        }
        assert_eq!(hechas, 30);
    }

    #[test]
    fn con_20_restantes_o_menos_espera_el_minuto() {
        let t0 = Instant::now();
        let mut c = LimiteDeCuenta::nuevo(POR_CUENTA, VENTANA, MINIMO_RESTANTE);
        c.registrar_peticion(t0);
        c.registrar_respuesta(
            t0,
            Senales {
                restantes: Some(21),
                ..Senales::default()
            },
        );
        assert!(c.espera(t0).is_zero());
        c.registrar_respuesta(
            t0,
            Senales {
                restantes: Some(20),
                ..Senales::default()
            },
        );
        assert_eq!(
            c.espera(t0 + 10 * S),
            50 * S,
            "otra integración está usando el límite"
        );
    }

    #[test]
    fn retry_after_y_429_se_respetan() {
        let t0 = Instant::now();
        let mut c = LimiteDeCuenta::nuevo(POR_CUENTA, VENTANA, MINIMO_RESTANTE);
        c.registrar_respuesta(
            t0,
            Senales {
                limitada: true,
                reintentar_en: Some(7 * S),
                restantes: Some(0),
            },
        );
        assert_eq!(c.espera(t0), 7 * S);
        c.registrar_respuesta(
            t0,
            Senales {
                limitada: true,
                ..Senales::default()
            },
        );
        assert_eq!(c.espera(t0), 60 * S, "sin Retry-After, una ventana entera");
        c.bloquear_hasta(t0 + 5 * S);
        assert_eq!(
            c.espera(t0),
            60 * S,
            "un bloqueo más corto no acorta el que había"
        );
    }
}
