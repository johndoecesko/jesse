import React from "react";

interface JesseLogoProps {
  size?: number;
  className?: string;
}

export const JesseLogo: React.FC<JesseLogoProps> = ({
  size = 20,
  className = "",
}) => (
  <svg
    xmlns="http://www.w3.org/2000/svg"
    viewBox="0 0 512 512"
    width={size}
    height={size}
    className={className}
    aria-label="Jesse"
  >
    <rect
      x="16"
      y="16"
      width="480"
      height="480"
      rx="96"
      fill="#0E0F11"
      stroke="#F59E0B"
      strokeWidth="24"
    />
    <rect
      x="48"
      y="48"
      width="416"
      height="416"
      rx="64"
      fill="none"
      stroke="#F59E0B"
      strokeOpacity="0.25"
      strokeWidth="6"
    />
    <text
      x="86"
      y="128"
      fill="#F59E0B"
      fontFamily="JetBrains Mono, Consolas, monospace"
      fontSize="56"
      fontWeight="700"
    >
      01
    </text>
    <text
      x="256"
      y="340"
      textAnchor="middle"
      fill="#ECEEF2"
      fontFamily="Inter, Segoe UI, sans-serif"
      fontSize="228"
      fontWeight="800"
      letterSpacing="-8"
    >
      Je
    </text>
    <rect x="156" y="396" width="200" height="14" rx="7" fill="#F59E0B" />
  </svg>
);
