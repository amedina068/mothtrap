<?php

namespace App\Http\Requests\Settings;

use App\Actions\Organizations\LastOwner;
use App\Concerns\PasswordValidationRules;
use App\Models\User;
use Illuminate\Contracts\Validation\ValidationRule;
use Illuminate\Foundation\Http\FormRequest;
use Illuminate\Validation\Validator;

class ProfileDeleteRequest extends FormRequest
{
    use PasswordValidationRules;

    /**
     * Get the validation rules that apply to the request.
     *
     * @return array<string, ValidationRule|array<mixed>|string>
     */
    public function rules(): array
    {
        return [
            'password' => $this->currentPasswordRules(),
        ];
    }

    /**
     * An organization always keeps one owner. The last owner of an
     * organization cannot delete the account, also when no other member
     * is in the organization.
     *
     * @return array<int, callable(Validator): void>
     */
    public function after(LastOwner $lastOwner): array
    {
        return [
            function (Validator $validator) use ($lastOwner): void {
                $user = $this->user();

                if ($validator->errors()->isNotEmpty() || ! $user instanceof User) {
                    return;
                }

                $organization = $lastOwner->organizationOnlyOwnedBy($user);

                if ($organization !== null) {
                    $validator->errors()->add(
                        'password',
                        "You are the last owner of {$organization->name}. Make another member an owner first.",
                    );
                }
            },
        ];
    }
}
