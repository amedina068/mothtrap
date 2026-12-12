// The shared auth.user prop. The server sends these fields only.
export type User = {
    id: number;
    name: string;
    email: string;
    two_factor_enabled: boolean;
};

export type Auth = {
    user: User;
};

export type TwoFactorConfigContent = {
    title: string;
    description: string;
    buttonText: string;
};
