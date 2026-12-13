//! Límite de intentos por clave (p. ej. inicios de sesión fallidos por IP) en una ventana de tiempo.
//! Vive en la memoria del proceso de la API: suficiente con una sola instancia (plan §3.4).

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Con más claves que estas, cada registro barre las que ya no tienen intentos en la ventana (así la
/// memoria no crece sin fin con IPs que pasaron una sola vez).
const CLAVES_ANTES_DE_BARRER: usize = 10_000;

type Eventos = HashMap<String, VecDeque<Instant>>;

#[derive(Debug)]
pub struct Limitador {
    maximo: usize,
    ventana: Duration,
    eventos: Mutex<Eventos>,
}

impl Limitador {
    pub fn nuevo(maximo: usize, ventana: Duration) -> Self {
        Self {
            maximo,
            ventana,
            eventos: Mutex::new(HashMap::new()),
        }
    }

    /// ¿La clave ya llegó al máximo dentro de la ventana?
    pub fn excedido(&self, clave: &str) -> bool {
        self.excedido_en(clave, Instant::now())
    }

    /// Anota un intento (fallido) de la clave.
    pub fn registrar(&self, clave: &str) {
        self.registrar_en(clave, Instant::now());
    }

    /// Anota un intento solo si la clave no llegó al máximo; `false` si ya llegó. Comprobar y anotar
    /// van juntos: peticiones en paralelo no se cuelan entre las dos cosas.
    pub fn consumir(&self, clave: &str) -> bool {
        self.consumir_en(clave, Instant::now())
    }

    fn excedido_en(&self, clave: &str, ahora: Instant) -> bool {
        let mut eventos = self.eventos();
        eventos.get_mut(clave).is_some_and(|cola| {
            olvidar_viejos(cola, ahora, self.ventana);
            cola.len() >= self.maximo
        })
    }

    fn registrar_en(&self, clave: &str, ahora: Instant) {
        let mut eventos = self.eventos();
        self.anotar(&mut eventos, clave, ahora);
    }

    fn consumir_en(&self, clave: &str, ahora: Instant) -> bool {
        let mut eventos = self.eventos();
        let lleno = eventos.get_mut(clave).is_some_and(|cola| {
            olvidar_viejos(cola, ahora, self.ventana);
            cola.len() >= self.maximo
        });
        if !lleno {
            self.anotar(&mut eventos, clave, ahora);
        }
        !lleno
    }

    fn anotar(&self, eventos: &mut Eventos, clave: &str, ahora: Instant) {
        if eventos.len() > CLAVES_ANTES_DE_BARRER {
            eventos.retain(|_, cola| {
                olvidar_viejos(cola, ahora, self.ventana);
                !cola.is_empty()
            });
        }
        let cola = eventos.entry(clave.to_owned()).or_default();
        olvidar_viejos(cola, ahora, self.ventana);
        cola.push_back(ahora);
    }

    /// Si otro hilo entró en pánico con el candado tomado, los datos siguen sirviendo (a lo sumo
    /// falta un intento): se siguen usando en lugar de quedarse sin límite.
    fn eventos(&self) -> MutexGuard<'_, Eventos> {
        self.eventos.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn olvidar_viejos(cola: &mut VecDeque<Instant>, ahora: Instant, ventana: Duration) {
    while cola.front().is_some_and(|t| ahora.duration_since(*t) >= ventana) {
        cola.pop_front();
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const VENTANA: Duration = Duration::from_secs(60);

    #[test]
    fn bloquea_al_llegar_al_maximo_y_libera_al_pasar_la_ventana() {
        let limitador = Limitador::nuevo(2, VENTANA);
        let inicio = Instant::now();
        assert!(!limitador.excedido_en("ip", inicio));
        limitador.registrar_en("ip", inicio);
        limitador.registrar_en("ip", inicio + Duration::from_secs(10));
        assert!(limitador.excedido_en("ip", inicio + Duration::from_secs(20)));
        assert!(!limitador.excedido_en("otra", inicio));
        // Al minuto del primer intento queda uno solo en la ventana.
        assert!(!limitador.excedido_en("ip", inicio + VENTANA));
    }

    #[test]
    fn consumir_anota_hasta_el_maximo_y_despues_rechaza_sin_anotar() {
        let limitador = Limitador::nuevo(2, VENTANA);
        let inicio = Instant::now();
        assert!(limitador.consumir_en("ip", inicio));
        assert!(limitador.consumir_en("ip", inicio));
        assert!(!limitador.consumir_en("ip", inicio));
        assert!(!limitador.consumir_en("ip", inicio + Duration::from_secs(30)));
        // Los rechazos no cuentan: al vencer los dos primeros, vuelve a haber cupo.
        assert!(limitador.consumir_en("ip", inicio + VENTANA));
    }

    #[test]
    fn con_muchas_claves_olvida_las_que_ya_no_tienen_intentos() {
        let limitador = Limitador::nuevo(5, VENTANA);
        let inicio = Instant::now();
        for n in 0..=CLAVES_ANTES_DE_BARRER {
            limitador.registrar_en(&format!("ip-{n}"), inicio);
        }
        limitador.registrar_en("nueva", inicio + VENTANA);
        assert_eq!(limitador.eventos().len(), 1);
    }

    #[test]
    fn un_candado_envenenado_no_deja_sin_limite() {
        let limitador = std::sync::Arc::new(Limitador::nuevo(1, VENTANA));
        limitador.registrar("ip");
        let otro = limitador.clone();
        let _ = std::thread::spawn(move || {
            let _candado = otro.eventos.lock();
            panic!("pánico con el candado tomado");
        })
        .join();
        assert!(limitador.eventos.is_poisoned());
        assert!(limitador.excedido("ip"));
    }
}
