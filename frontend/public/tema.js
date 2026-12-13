// Aplica el tema guardado antes de pintar la página (evita el parpadeo). Lo guarda en
// `notiasis_tema`.
try {
  var tema = localStorage.getItem('notiasis_tema');
  if (tema) document.documentElement.setAttribute('data-theme', JSON.parse(tema));
} catch (e) {}
