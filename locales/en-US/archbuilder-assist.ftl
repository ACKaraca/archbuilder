# Messages owned by archbuilder-assist: the model providers and the assistant
# (crates/archbuilder-assist/src).

ab-assist-config-invalid = The assistant's provider setting "{ $setting }" cannot be used.
ab-assist-insecure-url = The provider's address must start with https, except for a model that runs on this computer.
ab-assist-key-missing = The environment variable { $variable }, which should hold the provider's key, is not set.
ab-assist-unreachable = The provider could not be reached, or the connection broke.
ab-assist-timeout = The provider did not answer in time.
ab-assist-key-refused = The provider refused the key (status { $status }).
ab-assist-provider-busy = The provider is busy or a usage limit is reached (status { $status }). { $message }
ab-assist-provider-error = The provider answered with an error (status { $status }). { $message }
ab-assist-reply-invalid = The provider's answer could not be read. Check that the provider kind and the address belong together.
ab-assist-reply-too-large = The provider's answer is too large.
ab-assist-stale = The document changed since the proposal was made. Ask again to get a proposal for the current state.
ab-assist-out-of-reach = The proposal may not change { $object }: it is protected or outside the scope of the request.
ab-assist-too-many-changes = A proposal may touch at most { $limit } objects.
