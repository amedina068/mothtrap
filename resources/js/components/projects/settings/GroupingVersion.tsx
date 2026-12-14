/** The grouping version of a project, with what grouping does. It is read-only. */
export function GroupingVersion({ version }: { version: number }) {
    return (
        <div className="grid gap-1">
            <h3 className="text-sm font-medium text-foreground">
                Grouping version{' '}
                <span className="font-mono text-[0.8125rem]">v{version}</span>
            </h3>
            <p className="text-sm text-muted-foreground">
                rustybar puts the events with the same fingerprint in one issue.
                The fingerprint comes from the error type and the stack trace.
                New issues use this version. A new version does not split the
                existing issues.
            </p>
        </div>
    );
}
