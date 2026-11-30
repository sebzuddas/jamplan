/** @type {import("@sveltejs/vite-plugin-svelte").SvelteConfig} */
export default {
  compilerOptions: {
    // Inject component CSS from the component's JS instead of separate virtual CSS modules.
    // The webview's cache could request those modules on their own after a dev-server restart,
    // which failed and left the whole UI unstyled.
    css: 'injected',
    // No hot component swapping: with injected CSS it dropped the styles of swapped components.
    // Edits trigger a full page reload instead; the open project is restored on load.
    hmr: false,
  },
}
