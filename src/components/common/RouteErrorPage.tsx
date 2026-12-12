import { useState } from 'react';
import { Navigate, isRouteErrorResponse, useNavigate, useRouteError } from 'react-router-dom';
import { useTranslation } from 'react-i18next';
import { AlertTriangle, ChevronDown, Home, RotateCw } from 'lucide-react';

function describeError(error: unknown): string {
    if (isRouteErrorResponse(error)) return `${error.status} ${error.statusText}`;
    if (error instanceof Error) return `${error.name}: ${error.message}${error.stack ? `\n\n${error.stack}` : ''}`;
    try {
        return JSON.stringify(error, null, 2);
    } catch {
        return String(error);
    }
}

/**
 * Shown when a page throws while rendering or its code chunk fails to load.
 * Replaces the old behaviour of silently redirecting to the dashboard, which
 * hid crashes and made them impossible to report.
 */
export default function RouteErrorPage() {
    const error = useRouteError();
    const navigate = useNavigate();
    const { t } = useTranslation();
    const [showDetails, setShowDetails] = useState(false);

    // Unknown URLs still go home, as before.
    if (isRouteErrorResponse(error) && error.status === 404) {
        return <Navigate to="/" replace />;
    }

    const details = describeError(error);
    const isChunkError = /dynamically imported module|Importing a module script failed|Loading chunk/i.test(details);

    return (
        <div role="alert" className="h-full w-full overflow-y-auto flex items-center justify-center p-6">
            <div className="max-w-lg w-full bg-white dark:bg-base-100 rounded-2xl border border-gray-100 dark:border-base-200 shadow-sm p-8 text-center space-y-4">
                <div className="mx-auto w-14 h-14 rounded-2xl bg-amber-50 dark:bg-amber-950/40 flex items-center justify-center">
                    <AlertTriangle className="w-7 h-7 text-amber-500" aria-hidden="true" />
                </div>
                <div className="space-y-1">
                    <h1 className="text-lg font-semibold text-gray-900 dark:text-gray-100">
                        {t('error_page.title', 'Something went wrong on this page')}
                    </h1>
                    <p className="text-sm text-gray-500 dark:text-gray-400">
                        {isChunkError
                            ? t('error_page.chunk_desc', 'Part of the app could not be loaded, usually right after an update. Reloading fixes it.')
                            : t('error_page.desc', 'Your data is safe. Reload the page or go back to the dashboard. If it keeps happening, copy the details below when reporting it.')}
                    </p>
                </div>
                <div className="flex flex-wrap items-center justify-center gap-2">
                    <button
                        type="button"
                        onClick={() => window.location.reload()}
                        className="px-4 py-2 rounded-lg bg-blue-600 hover:bg-blue-700 text-white text-sm font-medium inline-flex items-center gap-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-blue-500 focus-visible:ring-offset-2"
                    >
                        <RotateCw className="w-4 h-4" aria-hidden="true" />
                        {t('error_page.reload', 'Reload')}
                    </button>
                    <button
                        type="button"
                        onClick={() => navigate('/', { replace: true })}
                        className="px-4 py-2 rounded-lg bg-gray-100 hover:bg-gray-200 dark:bg-base-200 dark:hover:bg-base-300 text-gray-800 dark:text-gray-100 text-sm font-medium inline-flex items-center gap-2 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-blue-500"
                    >
                        <Home className="w-4 h-4" aria-hidden="true" />
                        {t('error_page.home', 'Back to dashboard')}
                    </button>
                </div>
                <div className="text-left">
                    <button
                        type="button"
                        onClick={() => setShowDetails((v) => !v)}
                        aria-expanded={showDetails}
                        className="text-xs text-gray-500 hover:text-gray-700 dark:text-gray-400 dark:hover:text-gray-200 inline-flex items-center gap-1"
                    >
                        <ChevronDown className={`w-3.5 h-3.5 transition-transform ${showDetails ? 'rotate-180' : ''}`} aria-hidden="true" />
                        {t('error_page.details', 'Technical details')}
                    </button>
                    {showDetails && (
                        <pre className="mt-2 max-h-56 overflow-auto rounded-lg bg-gray-50 dark:bg-base-200 p-3 text-[11px] leading-relaxed text-gray-700 dark:text-gray-300 whitespace-pre-wrap break-all select-text">
                            {details}
                        </pre>
                    )}
                </div>
            </div>
        </div>
    );
}
