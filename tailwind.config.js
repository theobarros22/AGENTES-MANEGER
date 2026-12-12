import daisyui from "daisyui";
import containerQueries from "@tailwindcss/container-queries";

const baseColor = (variable) => `color-mix(in srgb, var(${variable}) calc(100% * <alpha-value>), transparent)`;

/*
 * Design tokens (see docs/DESIGN.md).
 *
 * Direction taken with the unslop skill by Damir Sokolovsky (@heydamir),
 * https://github.com/heydamir/unslop, CC BY 4.0. The dark ramp is anchored on
 * Dark Reader's default dark scheme (#181a1b background, #e8e6e3 text).
 *
 * Every neutral family (gray, slate, zinc, neutral, stone) points to one ramp,
 * and every decorative hue that used to compete for attention (blue, sky, cyan,
 * teal, indigo, violet, purple, fuchsia, pink) points to the single accent ramp.
 * Semantic colors (emerald/green, amber/yellow/orange, red/rose) keep their meaning.
 */
const night = {
    50: '#f6f6f5',
    100: '#ecebea',
    200: '#dcdad7',
    300: '#c4c2be',
    400: '#a9a7a3',
    500: '#8a8884',
    600: '#605f5c',
    700: '#3a3d3f',
    800: '#26292b',
    900: '#1e2022',
    950: '#181a1b',
};

// Signal blue: the only accent. Used for the primary action, the selection and the one figure that matters.
const signal = {
    50: '#eef3ff',
    100: '#dde6fd',
    200: '#bdcdf8',
    300: '#94adf0',
    400: '#7b98e8',
    500: '#5b7ddb',
    600: '#4466c4',
    700: '#3753a3',
    800: '#2d4380',
    900: '#263862',
    950: '#18223b',
};

/** @type {import('tailwindcss').Config} */
export default {
    content: [
        "./index.html",
        "./src/**/*.{js,ts,jsx,tsx}",
    ],
    darkMode: 'class',
    theme: {
        extend: {
            colors: {
                'base-100': baseColor('--color-base-100'),
                'base-200': baseColor('--color-base-200'),
                'base-300': baseColor('--color-base-300'),
                'base-content': baseColor('--color-base-content'),
                gray: night,
                slate: night,
                zinc: night,
                neutral: night,
                stone: night,
                blue: signal,
                sky: signal,
                cyan: signal,
                teal: signal,
                indigo: signal,
                violet: signal,
                purple: signal,
                fuchsia: signal,
                pink: signal,
                night,
                signal,
            },
            fontFamily: {
                sans: ['"Geist Variable"', '-apple-system', 'BlinkMacSystemFont', '"Segoe UI"', 'Roboto', 'sans-serif'],
                mono: ['"Geist Mono Variable"', 'ui-monospace', 'SFMono-Regular', 'Menlo', 'Consolas', 'monospace'],
            },
            // Hierarchy comes from size and color, not weight: heavy weights collapse to 600.
            fontWeight: {
                bold: '600',
                extrabold: '600',
                black: '600',
            },
            // Uppercase labels keep only a hint of tracking.
            letterSpacing: {
                wide: '0.01em',
                wider: '0.02em',
                widest: '0.04em',
            },
            transitionTimingFunction: {
                DEFAULT: 'cubic-bezier(0.22, 1, 0.36, 1)',
                out: 'cubic-bezier(0.22, 1, 0.36, 1)',
            },
            transitionDuration: {
                DEFAULT: '160ms',
            },
        },
    },
    plugins: [daisyui, containerQueries],
    daisyui: {
        themes: [
            {
                light: {
                    "primary": signal[600],
                    "primary-content": "#ffffff",
                    "secondary": night[600],
                    "accent": signal[600],
                    "neutral": night[900],
                    "base-100": "#ffffff",
                    "base-200": night[50],
                    "base-300": night[100],
                    "base-content": night[950],
                    "info": signal[600],
                    "success": "#16a34a",
                    "warning": "#d97706",
                    "error": "#dc2626",
                },
            },
            {
                dark: {
                    "primary": signal[400],
                    "primary-content": night[950],
                    "secondary": night[400],
                    "accent": signal[400],
                    "neutral": night[800],
                    // Page is night-950 (#181a1b); daisyUI bases are the raised steps above it.
                    "base-100": night[900],
                    "base-200": "#232628",
                    "base-300": "#2c2f31",
                    "base-content": "#e8e6e3",
                    "info": signal[400],
                    "success": "#4cc38a",
                    "warning": "#e0a43a",
                    "error": "#e5484d",
                },
            },
        ],
        darkTheme: "dark",
    },
}
