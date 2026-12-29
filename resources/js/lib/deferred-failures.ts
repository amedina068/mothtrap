import type { Page, PendingVisit, VisitId } from '@inertiajs/core';
import { router } from '@inertiajs/react';

/** Inertia sets `deferredProps` on its own request for the deferred props. */
type Visit = PendingVisit & { deferredProps?: boolean };

/**
 * If the server cannot load a deferred prop, it names the prop in
 * `rescuedProps`, and `<Deferred>` shows its `rescue` content with "Try
 * again". If the network fails, no answer arrives, and Inertia shows the
 * skeleton with no end. This listener names the props of such a request in
 * `rescuedProps` too, so each `<Deferred>` and `useDeferredProp` handles the
 * two failures in one way. A retry that loads the prop removes the name.
 *
 * After an upgrade of Mothtrap, the server answers a partial reload with the
 * new asset version and no data. Inertia ignores that answer, so a retry
 * loads the full page in place of the part. A live poll does not: a reload
 * that the person did not ask for can lose typed text.
 *
 * It waits until no other request runs. An answer that arrives at the same
 * time also replaces the page object, and one of the two changes gets lost.
 */
export function watchDeferredFailures(): () => void {
    const running = new Set<VisitId>();
    const answered = new Set<VisitId>();
    const failed = new Set<string>();
    const retries = new Set<VisitId>();
    let rescued: string[] = [];
    let props: Page['props'] | undefined;

    const remember = (page: Page) => {
        rescued = page.rescuedProps ?? [];
        props = page.props;
    };
    const onAnswer = (page?: Page, visitId?: VisitId) => {
        if (page) {
            remember(page);
        }

        if (visitId) {
            answered.add(visitId);
        }
    };

    function onFinish(visit: Visit): void {
        const hasAnswer = answered.delete(visit.id);
        running.delete(visit.id);
        retries.delete(visit.id);

        // A visit to another page cancels the requests of the page.
        if (
            visit.deferredProps &&
            !hasAnswer &&
            !visit.cancelled &&
            !visit.interrupted
        ) {
            visit.only.forEach((name) => failed.add(name));
        }

        if (failed.size === 0 || running.size > 0) {
            return;
        }

        // A newer request can have loaded the prop, for example after a
        // change of a filter. Its value stays on the page.
        const missing = [...failed].filter(
            (name) => props?.[name] === undefined,
        );
        failed.clear();

        if (missing.length === 0) {
            return;
        }

        rescued = [...new Set([...rescued, ...missing])];

        // The type of the options does not have `rescuedProps`. The test of
        // this file uses the real Inertia, so it fails if this stops working.
        const change: Parameters<typeof router.replace>[0] &
            Pick<Page, 'rescuedProps'> = {
            rescuedProps: rescued,
            preserveFlash: true,
            preserveScroll: true,
            preserveState: true,
        };
        router.replace(change);
    }

    const stops = [
        router.on('start', ({ detail: { visit } }) => {
            // A prefetch does not change the page.
            if (visit.prefetch) {
                return;
            }

            running.add(visit.id);

            if ((visit as Visit).deferredProps) {
                visit.only.forEach((name) => failed.delete(name));
            } else if (visit.only.some((name) => rescued.includes(name))) {
                retries.add(visit.id);
            }
        }),
        router.on('success', ({ detail }) =>
            onAnswer(detail.page, detail.visitId),
        ),
        // A page with validation errors gives `error` in place of `success`.
        router.on('error', ({ detail }) =>
            onAnswer(detail.page, detail.visitId),
        ),
        router.on('navigate', ({ detail }) => {
            failed.clear();
            remember(detail.page);
        }),
        router.on('clientVisit', ({ detail }) => remember(detail.page)),
        router.on('location', ({ detail }) => {
            if (detail.versionChange && retries.size > 0) {
                window.location.reload();
            }
        }),
        router.on('finish', ({ detail }) => onFinish(detail.visit)),
    ];

    return () => stops.forEach((stop) => stop());
}
