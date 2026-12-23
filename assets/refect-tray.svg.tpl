<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64">
  <title>Refect</title>
  <desc>Refect's four faders in the theme's main color, sized for the tray.</desc>
  <defs>
    <linearGradient id="main" gradientUnits="userSpaceOnUse" x1="2" y1="2" x2="19" y2="18">
      <stop stop-color="{{ icon_main }}"/>
      <stop offset="1" stop-color="{{ icon_main_end }}"/>
    </linearGradient>
  </defs>
  <!-- The app's four faders, widened to fill the tray box. -->
  <g transform="translate(32 32) scale(3.2) translate(-10.5 -9.5)" fill="none" stroke="url(#main)" stroke-width="2.9" stroke-linecap="round">
    <path d="M3 12V16.5M8 4.5V16.5M13 8.5V16.5M18 2.5V16.5"/>
  </g>
</svg>
