import { Banner } from '@/components/common/Banner';
import { Button } from '@/components/ui/button';

type SaveFailureBannerProps = {
    /** What was not saved, for example "The rule was not saved." */
    title: string;
    /** The message from `useSaveFailure`. Null shows nothing. */
    failure: string | null;
    processing: boolean;
};

/**
 * The failure of a form save with a Try again button. Put it inside the
 * form: Try again submits the form again.
 */
export function SaveFailureBanner({
    title,
    failure,
    processing,
}: SaveFailureBannerProps) {
    if (failure === null) {
        return null;
    }

    return (
        <Banner
            variant="destructive"
            title={title}
            action={
                <Button
                    type="submit"
                    variant="outline"
                    size="sm"
                    loading={processing}
                >
                    Try again
                </Button>
            }
        >
            {failure}
        </Banner>
    );
}
