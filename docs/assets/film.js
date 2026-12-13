// The film plays muted while it is on screen and pauses when you scroll away.
// It never starts by itself for people who ask for reduced motion, or after they pause it.
const video = document.getElementById('film-video');
const sound = document.getElementById('film-sound');
const reduceMotion = matchMedia('(prefers-reduced-motion: reduce)');
let userPaused = false;
let ourPause = false;

sound.hidden = false;
const showSound = () => {
  sound.textContent = video.muted ? 'Turn sound on' : 'Turn sound off';
};
sound.addEventListener('click', () => {
  video.muted = !video.muted;
  if (!video.muted) video.play();
  showSound();
});
video.addEventListener('volumechange', showSound);

// Tell our own pauses (scrolled away) apart from the viewer's.
video.addEventListener('pause', () => {
  if (!ourPause) userPaused = true;
  ourPause = false;
});
video.addEventListener('play', () => {
  userPaused = false;
});

new IntersectionObserver(
  ([entry]) => {
    if (entry.isIntersecting) {
      if (!userPaused && !reduceMotion.matches && video.paused) video.play().catch(() => {});
    } else if (!video.paused) {
      ourPause = true;
      video.pause();
    }
  },
  {threshold: 0.5},
).observe(video);
