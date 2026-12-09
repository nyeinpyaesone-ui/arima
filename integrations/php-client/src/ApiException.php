<?php

declare(strict_types=1);

namespace Arima\\ErpApi;

use RuntimeException;

final class ApiException extends RuntimeException
{
    public function __construct(
        public readonly int $statusCode,
        public readonly string $responseBody,
        public readonly array $responseHeaders = [],
    ) {
        parent::__construct(sprintf('ARIMA API returned HTTP %d.', $statusCode), $statusCode);
    }

    public function json(): mixed
    {
        if ($this->responseBody === '') {
            return null;
        }

        try {
            return json_decode($this->responseBody, true, 512, JSON_THROW_ON_ERROR);
        } catch (\\JsonException) {
            return null;
        }
    }
}
