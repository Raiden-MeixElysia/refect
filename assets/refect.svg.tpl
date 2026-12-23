<svg xmlns="http://www.w3.org/2000/svg" width="512" height="512" viewBox="0 0 512 512">
  <title>Refect</title>
  <desc>Refect's four faders in the theme's main color, on a rounded body tile with a hard shadow.</desc>
  <defs>
    <linearGradient id="main" gradientUnits="userSpaceOnUse" x1="2" y1="2" x2="19" y2="18">
      <stop stop-color="{{ icon_main }}"/>
      <stop offset="1" stop-color="{{ icon_main_end }}"/>
    </linearGradient>
  </defs>
  <g transform="translate(256 256) scale(1.2) translate(-256 -256)">
    <!-- The tile; one hard shadow, as Hype's slides. -->
    <rect x="76" y="76" width="360" height="360" rx="56" fill="{{ icon_shadow }}" transform="translate(0 8)"/>
    <rect x="76" y="76" width="360" height="360" rx="56" fill="{{ icon_body }}" stroke="{{ icon_edge }}" stroke-width="6"/>
    <!-- The app's four faders, in the theme's main gradient. -->
    <g transform="translate(256 256) scale(15.5) translate(-10.5 -9.5)" fill="none" stroke="url(#main)" stroke-width="2.6" stroke-linecap="round">
      <path d="M3 12V16.5M8 4.5V16.5M13 8.5V16.5M18 2.5V16.5"/>
    </g>
  </g>
</svg>
